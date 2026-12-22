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
    match action {
        UiAction::None | UiAction::Occlude => {}
        UiAction::Nav(v) => state.navigate_to(v),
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
        UiAction::PlayCollection(ct, id) => state.play_collection_now(ct, id),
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
        UiAction::OpenTrackMenu(track, x, y) => state.open_track_menu(track, x, y),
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
        UiAction::OpenCreatePlaylistModal(pending) => state.open_create_playlist_modal(pending),
        UiAction::CloseCreatePlaylistModal => {
            state.create_playlist_modal = None;
            if state.focused_input == InputField::NewPlaylistName {
                state.focused_input = InputField::None;
            }
        }
        UiAction::SubmitCreatePlaylist => state.submit_create_playlist(),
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
        UiAction::WinClose => unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, Default::default(), Default::default());
        },
        UiAction::SetLightTheme(light) => {
            state.settings.light_theme = light;
            state.clear_blur_lyrics_flag = true;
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
        UiAction::ToggleLyricsTranslation => {
            state.settings.lyrics_translation = !state.settings.lyrics_translation;
            if state.settings.lyrics_translation
                && state.translation_source_pref == TranslationSourcePref::Off
            {
                state.translation_source_pref = TranslationSourcePref::Auto;
            } else if !state.settings.lyrics_translation {
                state.translation_source_pref = TranslationSourcePref::Off;
            }
            state.save_settings();
            state.clear_blur_lyrics_flag = true;
            if state.settings.lyrics_translation
                && !state.lyrics_lines.is_empty()
                && !crate::lyrics_ext::has_translations(&state.lyrics_lines)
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
        UiAction::SetAudioQuality(q) => state.set_audio_quality(q),
        UiAction::SetSpotifyAudioQuality(q) => state.set_spotify_audio_quality(q),
        UiAction::ToggleSettingsApple => {
            state.settings_am_expanded = !state.settings_am_expanded;
        }
        UiAction::ToggleSettingsSpotify => {
            state.settings_sp_expanded = !state.settings_sp_expanded;
        }
        UiAction::ToggleSoundCheck => state.toggle_sound_check(),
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
            state.translation_source_menu = None;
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
        UiAction::ToggleTranslationSourceMenu(ax, ay, open_up) => {
            state.lyrics_source_menu = None;
            if state.translation_source_menu.is_some() {
                state.translation_source_menu = None;
            } else {
                state.translation_source_menu = Some((ax, ay, open_up));
            }
        }
        UiAction::CloseTranslationSourceMenu => state.translation_source_menu = None,
        UiAction::SetTranslationSourcePref(pref) => {
            state.translation_source_menu = None;
            state.translation_source_pref = pref;
            state.settings.lyrics_translation = pref != TranslationSourcePref::Off;
            state.save_settings();
            state.clear_blur_lyrics_flag = true;
            let now = Instant::now();
            state.toast = Some((
                format!("已切換翻譯來源：{}", pref.label()),
                false,
                now,
                now + std::time::Duration::from_secs(3),
            ));
            if pref != TranslationSourcePref::Off {
                state.refetch_current_lyrics();
            }
        }
    }
}
