use super::*;

/// Lines come into focus this much before they are sung.
pub const LYRIC_LEAD_MS: i64 = 140;

/// Redraw interval while a song plays and nothing but the progress and the glow moves.
const TRANSPORT_INTERVAL: Duration = Duration::from_millis(16);

/// Blur of a line by its distance from the current one. Nothing is blurred while reading.
fn lyric_blur(distance: usize, reading: bool) -> f32 {
    if reading {
        return 0.0;
    }
    match distance {
        0 => 0.0,
        1 => 0.7,
        2 => 1.6,
        3 => 2.4,
        _ => 3.2,
    }
}

impl AppState {
    pub fn smooth_position_sec(&self) -> f64 {
        if let Some(preview) = self.scrub_preview_sec {
            return if self.snap.duration_sec > 0.0 {
                preview.clamp(0.0, self.snap.duration_sec)
            } else {
                preview.max(0.0)
            };
        }
        let base = self.snap.position_sec;
        let est = if self.snap.playing {
            let elapsed = self.snap_synced_at.elapsed().as_secs_f64();
            if self.active_platform == ActivePlatform::Spotify && spotify_soloist::is_ready() {
                base + elapsed
            } else if self.active_platform == ActivePlatform::Spotify {
                base + elapsed.min(3.5)
            } else {
                base + elapsed.min(1.5)
            }
        } else {
            base
        };
        if self.snap.duration_sec > 0.0 {
            est.clamp(0.0, self.snap.duration_sec)
        } else {
            est.max(0.0)
        }
    }

    pub fn current_art_url(&self) -> String {
        self.snap
            .now_playing
            .as_ref()
            .map(|tr| {
                if !tr.artwork.is_empty() {
                    tr.artwork.clone()
                } else {
                    tr.artwork_small.clone()
                }
            })
            .unwrap_or_default()
    }

    /// Requests async background download + RGBA decode of an artwork URL or local path.
    /// Main thread NEVER blocks on disk I/O or JPEG/PNG decoding!
    pub fn ensure_art_loaded(&mut self, url: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty() || self.art_decode_requested.contains(trimmed) {
            return;
        }
        // Negative cache with TTL: a failed URL may be retried after 60s
        // (e.g. transient network failure) instead of staying blank forever.
        if let Some(failed_at) = self.art_failed_at.get(trimmed) {
            if failed_at.elapsed() < Duration::from_secs(60) {
                return;
            }
        }
        self.art_failed_at.remove(trimmed);
        if self.art_failed_at.len() > 512 {
            self.art_failed_at
                .retain(|_, t| t.elapsed() < Duration::from_secs(60));
        }
        self.art_decode_requested.insert(trimmed.to_string());
        let key = trimmed.to_string();
        let tx = self.tx.clone();
        let rt = self.rt.clone();
        let semaphore = Arc::clone(&self.art_semaphore);
        rt.spawn(async move {
            // Bound concurrent artwork download/decode work; extra requests
            // wait here instead of all hitting disk/network at once.
            let _permit = semaphore.acquire_owned().await;
            let raw_bytes: Option<Vec<u8>> = if key.starts_with("data:image/") {
                key.find("base64,").and_then(|pos| {
                    use base64::Engine as _;
                    let b64 = key[pos + 7..].trim();
                    base64::engine::general_purpose::STANDARD.decode(b64).ok()
                })
            } else if key.starts_with("http://") || key.starts_with("https://") {
                // Use existing disk cache via art_cache::get_or_fetch
                let mut found = None;
                for _ in 0..45 {
                    if let Some(p) = art_cache::get_or_fetch(&key, &tokio::runtime::Handle::current()) {
                        found = Some(p);
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(80)).await;
                }
                found.and_then(|p| fs::read(&p).ok())
            } else {
                let clean = key.trim().trim_matches('"').trim_matches('\'');
                let p = PathBuf::from(clean);
                if p.exists() { fs::read(&p).ok() } else { None }
            };

            if let Some(bytes) = raw_bytes {
                let key_c = key.clone();
                let decoded = tokio::task::spawn_blocking(move || {
                    let img = image::load_from_memory(&bytes).ok()?;
                    // Cap decoded texture at 512x512 for razor-sharp covers with tiny VRAM!
                    let img = if img.width() > 512 || img.height() > 512 {
                        img.thumbnail(512, 512)
                    } else {
                        img
                    };
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    let mut mips = Vec::new();
                    let (mut mw, mut mh) = (w / 2, h / 2);
                    while mw.min(mh) >= 32 {
                        let small = image::imageops::thumbnail(&rgba, mw, mh);
                        mips.push((mw, mh, small.into_raw()));
                        mw /= 2;
                        mh /= 2;
                    }
                    let tone = match mips.last() {
                        Some((tw, th, px)) => Tone::from_rgba(*tw, *th, px),
                        None => Tone::from_rgba(w, h, &rgba),
                    };
                    Some(DecodedArt {
                        tone,
                        url: key_c,
                        width: w,
                        height: h,
                        rgba: rgba.into_raw(),
                        mips,
                    })
                })
                .await
                .ok()
                .flatten();
                if let Some(d) = decoded {
                    let _ = tx.send(UiMsg::ArtDecoded(d));
                    return;
                }
            }
            let _ = tx.send(UiMsg::ArtDecodeFailed(key));
        });
    }

    pub fn target_palette(&self) -> (u32, u32, u32) {
        if let Some(preset) = crate::personal::preset(&self.settings) {
            return (
                if self.settings.light_theme { preset.solid } else { preset.ink },
                preset.solid,
                preset.glow,
            );
        }
        if self.active_platform == ActivePlatform::Spotify {
            let def_ink = if self.settings.light_theme { 0x15803d } else { 0x1db954 };
            let def_solid = 0x1db954;
            let def_orb2 = 0x16a34a;
            if !self.settings.dynamic_accent || self.snap.now_playing.is_none() {
                return (def_ink, def_solid, def_orb2);
            }
        }
        let def_ink = if self.settings.light_theme {
            0x4338ca
        } else {
            0x818cf8
        };
        let def_solid = 0x4f46e5;
        let def_orb2 = 0x5c80ff;

        if !self.settings.dynamic_accent {
            return (def_ink, def_solid, def_orb2);
        }
        let Some(ref tr) = self.snap.now_playing else {
            return (def_ink, def_solid, def_orb2);
        };
        let is_light = self.settings.light_theme;
        let u_small = if !tr.artwork_small.is_empty() {
            tr.artwork_small.as_str()
        } else {
            tr.artwork.as_str()
        };
        let pal = art_cache::get_palette(u_small).or_else(|| art_cache::get_palette(&tr.artwork));
        let primary = art_cache::parse_hex_rgb(&tr.bg_color)
            .and_then(|rgb| art_cache::boost_and_tune_accent(rgb, is_light))
            .or_else(|| pal.and_then(|(p1, _)| art_cache::boost_and_tune_accent(p1, is_light)));
        let orb2 = pal
            .and_then(|(_, p2)| art_cache::boost_and_tune_accent(p2, is_light))
            .map(|(ink, _)| ink)
            .unwrap_or(def_orb2);
        if let Some((ink, solid)) = primary {
            (ink, solid, orb2)
        } else {
            (def_ink, def_solid, orb2)
        }
    }

    /// Playback position in lyric time, with the user's correction for this song applied.
    pub fn lyrics_pos_ms(&self) -> i64 {
        (self.smooth_position_sec() * 1000.0) as i64 + self.lyrics_offset_ms()
    }

    /// Moving lyrics are drawn at the full rate of the display.
    fn lyrics_in_view(&self) -> bool {
        let panel_open = if self.cinema_mode {
            !self.cinema_right_collapsed
        } else {
            self.imm_anim > 0.0 || self.cinema_anim > 0.0
        };
        !self.mini_mode
            && panel_open
            && self.immersive_tab == ImmersiveTab::Lyrics
            && self.lyrics_lines.iter().any(|l| l.start.is_some())
    }

    /// Time until the progress of the current song has to be drawn again.
    pub fn next_frame_in(&self, now: Instant) -> Duration {
        if !self.snap.playing {
            return Duration::MAX;
        }
        TRANSPORT_INTERVAL.saturating_sub(now.duration_since(self.last_transport_frame))
    }

    /// Whether the lyrics are read rather than followed, so that all lines have to be legible.
    fn is_reading_lyrics(&self) -> bool {
        !self.snap.playing
            || self.manual_lyrics_scroll_until.is_some()
            || self.current_active_lyric_idx().is_none()
    }

    pub fn begin_lyric_reading(&mut self) {
        self.manual_lyrics_scroll_until = Some(Instant::now() + Duration::from_secs(5));
    }

    pub fn current_active_lyric_idx(&self) -> Option<usize> {
        if self.lyrics_lines.is_empty() {
            return None;
        }
        let pos_ms = self.lyrics_pos_ms() + LYRIC_LEAD_MS;
        let mut active = None;
        for (i, line) in self.lyrics_lines.iter().enumerate() {
            if let Some(st) = line.start {
                if pos_ms >= st {
                    active = Some(i);
                } else {
                    break;
                }
            }
        }
        active
    }

    /// Advances all 240Hz springs, Continuity FLIP tracks, dynamic colors, and scroll physics.
    /// Returns `true` if another VSync frame should be rendered immediately (0% idle CPU when false!).
    pub fn step_animations(&mut self) -> bool {
        let now = Instant::now();
        let raw_dt = now.duration_since(self.last_frame_at).as_secs_f32();
        let dt = if raw_dt < 0.0005 {
            0.0
        } else {
            self.last_frame_at = now;
            raw_dt.min(0.033)
        };

        let mut active = false;

        self.imm_anim = self.imm_track.sample(now);
        if self.imm_track.is_active(now) {
            active = true;
        }
        self.cinema_anim = self.cinema_track.sample(now);
        if self.cinema_track.is_active(now) {
            active = true;
        }
        self.cinema_collapse_anim = self.cinema_collapse_track.sample(now);
        if self.cinema_collapse_track.is_active(now) {
            active = true;
        }
        self.imm_tab_pill_anim = self.imm_tab_pill_track.sample(now);
        if self.imm_tab_pill_track.is_active(now) {
            active = true;
        }
        let sidebar_dur = self.anim_dur(0.32);
        self.sidebar_track.set_target(
            if self.settings.sidebar_collapsed { 1.0 } else { 0.0 },
            sidebar_dur,
            EaseKind::NyxSpring,
            now,
        );
        self.sidebar_anim = self.sidebar_track.sample(now).clamp(0.0, 1.0);
        if self.sidebar_track.is_active(now) {
            active = true;
        }
        self.page_trans_anim = self.page_trans_track.sample(now);
        if self.page_trans_track.is_active(now) {
            active = true;
        }
        if let Some(ref f) = self.artwork_flight {
            if f.track.is_active(now) {
                active = true;
            } else {
                self.artwork_flight = None;
            }
        }

        // Smooth dynamic jewel accent lerp
        let (ink_u32, solid_u32, orb2_u32) = self.target_palette();
        let ink_t = rgb_u32_to_f32(ink_u32);
        let solid_t = rgb_u32_to_f32(solid_u32);
        let orb2_t = rgb_u32_to_f32(orb2_u32);
        let c_step = 1.0 - (-6.5 * dt).exp();
        for i in 0..3 {
            if (self.accent_ink_cur[i] - ink_t[i]).abs() > 0.002 {
                self.accent_ink_cur[i] += (ink_t[i] - self.accent_ink_cur[i]) * c_step;
                active = true;
            } else {
                self.accent_ink_cur[i] = ink_t[i];
            }
            if (self.accent_solid_cur[i] - solid_t[i]).abs() > 0.002 {
                self.accent_solid_cur[i] += (solid_t[i] - self.accent_solid_cur[i]) * c_step;
                active = true;
            } else {
                self.accent_solid_cur[i] = solid_t[i];
            }
            if (self.orb2_cur[i] - orb2_t[i]).abs() > 0.002 {
                self.orb2_cur[i] += (orb2_t[i] - self.orb2_cur[i]) * c_step;
                active = true;
            } else {
                self.orb2_cur[i] = orb2_t[i];
            }
        }

        let speed = self.settings.anim_speed;
        let dt_spring = if speed <= 0.01 {
            1.0
        } else {
            (dt * speed.clamp(0.4, 2.5)).min(0.08)
        };
        active |= if self.is_moon() { self.step_moon(dt, now) } else { self.step_motion(dt_spring, now) };

        // Living FP16 aurora phase + smooth 240Hz playback clock
        if self.snap.playing {
            if speed > 0.01 && self.settings.fluid_motion && (self.settings.ambient_glow || self.is_moon()) {
                self.fluid_phase = (self.fluid_phase + dt * 0.31) % (std::f32::consts::TAU * 8.0);
            }
            if self.lyrics_in_view() || self.next_frame_in(now).is_zero() {
                self.last_transport_frame = now;
                active = true;
            }
        }

        let dt_scroll = if speed <= 0.01 {
            1.0
        } else {
            (dt * speed.clamp(0.65, 2.2)).min(0.08)
        };

        if speed <= 0.01 {
            for spring in [
                &mut self.page_scroll,
                &mut self.sidebar_scroll,
                &mut self.queue_scroll,
                &mut self.lyrics_scroll_spring,
            ] {
                if spring.pos != spring.target {
                    active = true;
                }
                spring.snap(spring.target);
            }
        }
        // Smooth 240Hz wheel scroll springs
        if self.page_scroll.step(dt_scroll, SPRING_PAGE_SCROLL, 0.25, 1.0) {
            active = true;
        }
        if self.sidebar_scroll.step(dt_scroll, SPRING_PAGE_SCROLL, 0.25, 1.0) {
            active = true;
        }
        if self.queue_scroll.step(dt_scroll, SPRING_PAGE_SCROLL, 0.25, 1.0) {
            active = true;
        }

        if self.step_queue_drag(dt) {
            active = true;
        }

        // Tactile Play/Pause press spring
        self.play_press_spring
            .set_target(if self.play_pressed { 0.92 } else { 1.0 });
        let pp = if self.play_pressed {
            SPRING_PRESS_IN
        } else {
            SPRING_PRESS_OUT
        };
        if self.play_press_spring.step(dt_spring, pp, 0.001, 0.005) {
            active = true;
        }

        // AM-Light second-order Spring1D per-line lyrics focus & true Gaussian blur springs
        if (self.imm_anim > 0.05 || self.cinema_anim > 0.05) && !self.lyrics_lines.is_empty() {
            let n = self.lyrics_lines.len();
            if self.lyric_focus_springs.len() != n {
                self.lyric_focus_springs = vec![Spring1D::settled(0.0); n];
                self.lyric_blur_springs = vec![Spring1D::settled(2.2); n];
            }
            if self.snap.playing
                && self.drag_target != DragTarget::LyricsScroll
                && self.manual_lyrics_scroll_until.is_some_and(|t| now >= t)
            {
                self.manual_lyrics_scroll_until = None;
                active = true;
            }
            let active_idx = self.current_active_lyric_idx();
            let reading = self.is_reading_lyrics();
            let read_target = if reading { 1.0 } else { 0.0 };
            if (self.lyrics_reading - read_target).abs() > 0.004 {
                let ease = if speed <= 0.01 { 1.0 } else { 1.0 - (-14.0 * dt_spring).exp() };
                self.lyrics_reading += (read_target - self.lyrics_reading) * ease;
                active = true;
            } else {
                self.lyrics_reading = read_target;
            }
            let sharp = reading || self.settings.crisp_lyrics || self.is_moon();
            let hov = self.hovered_lyric_idx;
            for i in 0..n {
                let is_act = active_idx == Some(i);
                let is_hov = hov == Some(i);
                let dist = active_idx.map(|a| a.abs_diff(i)).unwrap_or(99);
                self.lyric_focus_springs[i].set_target(if is_act { 1.0 } else { 0.0 });
                let t_blur = lyric_blur(dist, sharp || is_hov);
                self.lyric_blur_springs[i].set_target(t_blur);
                if speed <= 0.01 {
                    let f = &mut self.lyric_focus_springs[i];
                    active |= f.pos != f.target;
                    f.snap(f.target);
                    self.lyric_blur_springs[i].snap(t_blur);
                }
                if self.lyric_focus_springs[i].step(dt_spring, SPRING_LYRIC_FOCUS, 0.002, 0.01) {
                    active = true;
                }
                if self.lyric_blur_springs[i].step(dt_spring, SPRING_LYRIC_BLUR, 0.02, 0.05) {
                    active = true;
                }
            }
            if self.lyrics_scroll_spring.step(dt_scroll, SPRING_LYRIC_SCROLL, 0.25, 1.0) {
                active = true;
            }
        }

        if let Some((_, _, started, until)) = self.toast {
            if now.duration_since(started).as_secs_f32() < 0.35
                || until.saturating_duration_since(now).as_secs_f32() < 0.35
            {
                active = true;
            }
        }
        if self.menu_shown_at.is_some_and(|at| now.duration_since(at).as_secs_f32() < 0.6) {
            active = true;
        }
        if let Some(ref m) = self.track_menu {
            if now.duration_since(m.opened_at).as_secs_f32() < 0.6 {
                active = true;
            }
        }
        if let Some(ref m) = self.playlist_menu {
            if now.duration_since(m.opened_at).as_secs_f32() < 0.6 {
                active = true;
            }
        }
        if let Some(ref m) = self.playlist_modal {
            if now.duration_since(m.opened_at).as_secs_f32() < 0.6 {
                active = true;
            }
        }

        active
    }

    // ---- Navigation & Continuity Transitions ----

    #[inline]
    pub fn anim_dur(&self, base_s: f32) -> f32 {
        let spd = self.settings.anim_speed;
        if spd <= 0.01 {
            0.001
        } else {
            (base_s / spd.clamp(0.4, 2.5)).max(0.02)
        }
    }

    /// How far a menu that appeared at `shown_at` has opened (0 to 1).
    pub fn menu_progress(&self, shown_at: Instant, base_s: f32) -> f32 {
        crate::physics::nyx_spring(shown_at.elapsed().as_secs_f32() / self.anim_dur(base_s))
    }

    /// Returns the currently highlighted text slice (UTF-16 accurate) or active input text when selected.
    pub fn selected_text_string(&self) -> Option<String> {
        if let Some(ref sel) = self.text_selection {
            let lo = sel.anchor.min(sel.caret);
            let hi = sel.anchor.max(sel.caret);
            if hi > lo {
                let u16s: Vec<u16> = sel.text.encode_utf16().collect();
                let hi_c = hi.min(u16s.len());
                let lo_c = lo.min(hi_c);
                if hi_c > lo_c {
                    return Some(String::from_utf16_lossy(&u16s[lo_c..hi_c]));
                }
            }
        }
        if self.input_all_selected {
            let s = match self.focused_input {
                InputField::Search => self.search_query.as_str(),
                InputField::DisplayName => self.display_name_input.as_str(),
                InputField::AvatarUrl => self.avatar_url_input.as_str(),
                InputField::NewPlaylistName => self.new_playlist_input.as_str(),
                InputField::LibraryFilter => self.library_filter.as_str(),
                InputField::SpotifyClientId => self.spotify_client_id_input.as_str(),
                InputField::AppleToken => self.apple_token_input.as_str(),
                InputField::None => "",
            };
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
        None
    }

    pub fn trigger_page_transition(&mut self, dir: PageTransitionDir, dur_s: f32) {
        let now = Instant::now();
        self.need_stage_snapshot = true;
        self.page_trans_dir = dir;
        self.page_trans_track = AnimTrack::settled(0.0, now);
        self.page_trans_track
            .set_target(1.0, self.anim_dur(dur_s), EaseKind::NyxSpring, now);
        self.page_trans_anim = 0.0;
    }

    pub fn navigate_to(&mut self, view: ActiveView) {
        self.text_selection = None;
        let dir = if matches!(view, ActiveView::Detail | ActiveView::Artist) {
            PageTransitionDir::Forward
        } else {
            PageTransitionDir::Tab
        };
        if self.active_view != view {
            if !self.immersive_open && !self.cinema_mode {
                let dur = if self.is_moon() {
                    0.52
                } else if dir == PageTransitionDir::Forward {
                    0.48
                } else {
                    0.42
                };
                self.page_trans_sign = if view as usize >= self.active_view as usize { 1.0 } else { -1.0 };
                self.trigger_page_transition(dir, dur);
            }
            self.nav_history.push(self.active_view);
            self.nav_scroll_history.push(self.page_scroll.pos);
            if self.nav_history.len() > 24 {
                self.nav_history.remove(0);
                self.nav_scroll_history.remove(0);
            }
            self.active_view = view;
            self.page_scroll.snap(0.0);
        }
        if self.immersive_open || self.cinema_mode {
            self.set_immersive(false);
        }
        self.focused_input = InputField::None;
        self.input_all_selected = false;
    }

    pub fn navigate_back(&mut self) {
        let Some(prev) = self.nav_history.pop() else {
            return;
        };
        self.text_selection = None;
        let prev_scroll = self.nav_scroll_history.pop().unwrap_or(0.0);
        let leaving_detail = self.active_view == ActiveView::Detail;

        // Launch reverse 1:1 Shared-Element FLIP from Detail Hero -> Origin Card!
        if leaving_detail && self.settings.anim_speed > 0.01 {
            if let (Some(from_rect), Some(ref detail)) = (self.rect_detail_hero, &self.detail) {
                let target_key = self.detail_source_card_key.clone().filter(|k| self.card_rects.contains_key(k));
                if let Some(key) = target_key {
                    let now = Instant::now();
                    let to_r = if key.starts_with("sb:") { 6.0 } else { 10.0 };
                    let dur = self.anim_dur(if self.is_moon() { 0.40 } else { 0.42 });
                    self.artwork_flight = Some(ArtworkFlight {
                        from_rect,
                        from_radius: 16.0,
                        to_radius: to_r,
                        artwork_url: detail.artwork.clone(),
                        target: FlightTarget::Card(key),
                        track: {
                            let mut t = AnimTrack::settled(0.0, now);
                            t.set_target(1.0, dur, EaseKind::NyxSpring, now);
                            t
                        },
                    });
                }
            }
        }

        self.trigger_page_transition(PageTransitionDir::Back, if self.is_moon() { 0.38 } else { 0.42 });
        self.active_view = prev;
        self.page_scroll.snap(prev_scroll);
        self.focused_input = InputField::None;
        self.input_all_selected = false;
    }

    pub fn set_immersive(&mut self, open: bool) {
        let now = Instant::now();
        if open == self.immersive_open && !self.cinema_mode {
            return;
        }
        self.text_selection = None;
        let moon = self.is_moon();
        // The moon style crosses the whole window, which needs a little longer.
        let d_imm = self.anim_dur(if moon { 0.74 } else { 0.50 });
        let d_cin = self.anim_dur(if moon { 0.60 } else { 0.44 });
        if open {
            let rest = self.rect_dock_cover.map(|r| (r, 9.0));
            self.fly_song_cover(FlightTarget::ImmersiveCover, 18.0, rest, d_imm);
            self.immersive_open = true;
            self.cinema_mode = false;
            self.imm_track.set_target(1.0, d_imm, EaseKind::NyxSpring, now);
            self.cinema_track.set_target(0.0, d_cin, EaseKind::NyxSpring, now);
        } else {
            let from = if self.cinema_mode {
                self.rect_cin_cover.or(self.rect_imm_cover)
            } else {
                self.rect_imm_cover
            };
            let radius = if self.cinema_mode { 16.0 } else { 18.0 };
            self.fly_song_cover(FlightTarget::DockCover, 9.0, from.map(|r| (r, radius)), d_cin);
            self.immersive_open = false;
            self.cinema_mode = false;
            self.imm_track.set_target(0.0, d_cin, EaseKind::NyxSpring, now);
            self.cinema_track.set_target(0.0, d_cin, EaseKind::NyxSpring, now);
        }
    }

    pub fn set_cinema(&mut self, open: bool) {
        // The song page of the moon style already fills the window.
        if self.is_moon() {
            self.set_immersive(open);
            return;
        }
        let now = Instant::now();
        if open == self.cinema_mode {
            return;
        }
        self.text_selection = None;
        let d = self.anim_dur(if open { 0.50 } else { 0.46 });
        if open {
            let rest = if self.immersive_open {
                self.rect_imm_cover.map(|r| (r, 18.0))
            } else {
                self.rect_dock_cover.map(|r| (r, 9.0))
            };
            self.fly_song_cover(FlightTarget::CinemaCover, 16.0, rest, d);
            self.immersive_open = true;
            self.cinema_mode = true;
            self.imm_track.set_target(1.0, d, EaseKind::NyxSpring, now);
            self.cinema_track.set_target(1.0, d, EaseKind::NyxSpring, now);
            self.audio_device = win_audio::get_default_output_device();
        } else {
            self.fly_song_cover(FlightTarget::ImmersiveCover, 18.0, self.rect_cin_cover.map(|r| (r, 16.0)), d);
            self.cinema_mode = false;
            self.cinema_track.set_target(0.0, d, EaseKind::NyxSpring, now);
        }
    }

    pub fn set_immersive_tab(&mut self, tab: ImmersiveTab) {
        let now = Instant::now();
        self.immersive_tab = tab;
        let target = if tab == ImmersiveTab::Queue { 1.0 } else { 0.0 };
        let dur = self.anim_dur(if self.is_moon() { 0.36 } else { 0.42 });
        self.imm_tab_pill_track
            .set_target(target, dur, EaseKind::PillSpring, now);
    }

    pub fn toggle_cinema_panel(&mut self, tab: ImmersiveTab) {
        let now = Instant::now();
        if !self.cinema_right_collapsed && self.immersive_tab == tab {
            self.cinema_right_collapsed = true;
            let dur = self.anim_dur(0.44);
            self.cinema_collapse_track
                .set_target(1.0, dur, EaseKind::NyxSpring, now);
        } else {
            self.set_immersive_tab(tab);
            if self.cinema_right_collapsed {
                self.cinema_right_collapsed = false;
                let dur = self.anim_dur(0.44);
                self.cinema_collapse_track
                    .set_target(0.0, dur, EaseKind::NyxSpring, now);
            }
        }
    }

    // ---- Sliders & Lyrics Scrollbar (SetCapture 240Hz Dragging) ----

    pub fn apply_slider(&mut self, target: DragTarget, mouse_x: f32, mouse_y: f32) {
        if target == DragTarget::LyricsScroll {
            let Some(r) = self.rect_lyrics_track else {
                return;
            };
            if r.h <= 1.0 || self.lyrics_scroll_max <= 0.0 {
                return;
            }
            let frac = ((mouse_y - r.y) / r.h).clamp(0.0, 1.0);
            let next = frac * self.lyrics_scroll_max;
            self.lyrics_scroll_spring.snap(next);
            self.lyrics_scroll_initialized = true;
            self.begin_lyric_reading();
            return;
        }
        let rect = match target {
            DragTarget::DockSeek => self.rect_dock_seek,
            DragTarget::DockVol => self.rect_dock_vol,
            DragTarget::CinemaSeek => self.rect_cin_seek,
            DragTarget::CinemaVol => self.rect_cin_vol,
            DragTarget::LyricsScroll | DragTarget::QueueRow | DragTarget::None => None,
        };
        let Some(r) = rect else { return; };
        if r.w <= 1.0 {
            return;
        }
        let frac = ((mouse_x - r.x) / r.w).clamp(0.0, 1.0) as f64;
        match target {
            DragTarget::DockSeek | DragTarget::CinemaSeek => {
                if self.snap.duration_sec > 0.0 {
                    self.scrub_preview_sec = Some(self.snap.duration_sec * frac);
                    self.manual_lyrics_scroll_until = None;
                }
            }
            DragTarget::DockVol | DragTarget::CinemaVol => {
                self.snap.volume = frac;
                self.settings.volume = frac;
                let now = Instant::now();
                if now.duration_since(self.last_vol_ipc_at) >= Duration::from_millis(35) {
                    self.last_vol_ipc_at = now;
                    self.send_control("volume", Some(frac));
                }
            }
            DragTarget::LyricsScroll | DragTarget::QueueRow | DragTarget::None => {}
        }
    }

    // ---- Queue reordering ----

    pub fn begin_queue_drag(&mut self, row: usize, mouse_y: f32) {
        let (Some(area), Some(item)) = (self.rect_queue_area, self.snap.queue.get(row)) else {
            return;
        };
        let row_y = area.y + QUEUE_TOP + row as f32 * QUEUE_PITCH - self.queue_scroll.pos;
        self.queue_settle = None;
        self.queue_drag = Some(QueueDrag {
            from: row,
            to: row,
            id: item.track.effective_id().to_string(),
            grab_dy: mouse_y - row_y,
            shifts: vec![0.0; self.snap.queue.len()],
        });
        self.drag_target = DragTarget::QueueRow;
    }

    pub fn cancel_queue_drag(&mut self) {
        self.queue_drag = None;
        if self.drag_target == DragTarget::QueueRow {
            self.drag_target = DragTarget::None;
        }
    }

    /// Top of the dragged row, kept within the upcoming songs.
    pub fn dragged_row_y(&self) -> Option<f32> {
        let (d, area) = (self.queue_drag.as_ref()?, self.rect_queue_area?);
        let first = self.first_upcoming_row() as f32;
        let last = self.snap.queue.len().saturating_sub(1) as f32;
        let top = area.y + QUEUE_TOP - self.queue_scroll.pos;
        let y = self.mouse_y - d.grab_dy;
        Some(y.min(top + last * QUEUE_PITCH).max(top + first * QUEUE_PITCH))
    }

    pub fn first_upcoming_row(&self) -> usize {
        self.snap.queue.iter().position(|q| q.is_current).map_or(0, |i| i + 1)
    }

    /// Follows the pointer, scrolls near the edges and eases the other rows aside.
    fn step_queue_drag(&mut self, dt: f32) -> bool {
        let ease = 1.0 - (-24.0 * dt).exp();
        if let Some((_, ref mut offset)) = self.queue_settle {
            *offset -= *offset * ease;
            if offset.abs() < 0.4 {
                self.queue_settle = None;
            }
        }
        let first = self.first_upcoming_row();
        let count = self.snap.queue.len();
        let Some(ref mut d) = self.queue_drag else {
            return self.queue_settle.is_some();
        };
        // The queue may have moved on under the pointer.
        let row = (first..count)
            .filter(|&i| self.snap.queue[i].track.effective_id() == d.id)
            .min_by_key(|&i| i.abs_diff(d.from));
        let (Some(row), Some(area)) = (row, self.rect_queue_area) else {
            self.cancel_queue_drag();
            return true;
        };
        if d.shifts.len() != count || d.from != row {
            d.from = row;
            d.shifts = vec![0.0; count];
        }

        const EDGE: f32 = 44.0;
        let over_top = (area.y + EDGE - self.mouse_y).max(0.0);
        let over_bottom = (self.mouse_y - (area.bottom() - EDGE)).max(0.0);
        let speed = ((over_bottom - over_top) / EDGE).clamp(-1.6, 1.6) * 520.0;
        if speed != 0.0 {
            let next = (self.queue_scroll.pos + speed * dt).clamp(0.0, self.queue_scroll_max);
            self.queue_scroll.snap(next);
        }

        let y = self.mouse_y - d.grab_dy;
        let top = area.y + QUEUE_TOP - self.queue_scroll.pos;
        d.to = (((y - top) / QUEUE_PITCH).round().max(0.0) as usize).clamp(first, count - 1);
        for (i, shift) in d.shifts.iter_mut().enumerate() {
            let target = if i > d.from && i <= d.to {
                -QUEUE_PITCH
            } else if i < d.from && i >= d.to {
                QUEUE_PITCH
            } else {
                0.0
            };
            *shift += (target - *shift) * ease;
        }
        true
    }

    fn drop_queue_row(&mut self) {
        let y = self.dragged_row_y();
        let (Some(d), Some(area), Some(y)) = (self.queue_drag.take(), self.rect_queue_area, y) else {
            return;
        };
        let Some(item) = self.snap.queue.get(d.from) else {
            return;
        };
        let slot_y = area.y + QUEUE_TOP + d.to as f32 * QUEUE_PITCH - self.queue_scroll.pos;
        self.queue_settle = Some((d.to, y - slot_y));
        if d.to != d.from {
            let from = item.queue_index;
            self.edit_queue(QueueEdit::Move {
                from,
                to: (from + d.to).saturating_sub(d.from),
                id: d.id,
            });
        }
    }

    pub fn finish_drag(&mut self) {
        let target = self.drag_target;
        self.drag_target = DragTarget::None;
        match target {
            DragTarget::DockSeek | DragTarget::CinemaSeek => {
                if let Some(sec) = self.scrub_preview_sec.take() {
                    let now = Instant::now();
                    self.manual_lyrics_scroll_until = None;
                    self.snap.position_sec = sec;
                    self.snap_synced_at = now;
                    self.last_agent_pos_sec = sec;
                    self.seek_hold_until = Some(now + Duration::from_millis(450));
                    self.send_control("seek", Some(sec));
                }
            }
            DragTarget::DockVol | DragTarget::CinemaVol => {
                self.last_vol_ipc_at = Instant::now();
                self.settings.volume = self.snap.volume.clamp(0.0, 1.0);
                self.save_settings();
                self.send_control("volume", Some(self.snap.volume));
            }
            DragTarget::LyricsScroll => {
                self.begin_lyric_reading();
            }
            DragTarget::QueueRow => self.drop_queue_row(),
            DragTarget::None => {}
        }
    }
}
