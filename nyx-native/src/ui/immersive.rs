use super::*;

// ---- Immersive Lyrics & Queue Overlay (Mainline Nyx Canonical Two-Column Layout) ----

pub(super) fn render_immersive_overlay(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    stage: RectF,
    (panel, panel_r, veil_a): (RectF, f32, f32),
    imm_content_a: f32,
    frame: &mut UiFrame,
) {
    let veil = if pal.is_light {
        color_rgba(0xf7f9fe, 0.78 * veil_a)
    } else {
        color_rgba(0x0b0b10, 0.42 * veil_a)
    };
    gpu.fill_squircle(panel, panel_r, veil);
    if state.imm_anim > 0.25 {
        frame.push_hit(stage, UiAction::Occlude, false);
    }

    // Always compute the exact resting cover rect (zero slide drift!) so ArtworkFlight lands pixel-exact!
    let body_top_rest = stage.y + 72.0;
    let body_h = (stage.h - 178.0).max(200.0);
    let left_x = stage.x + 40.0;
    let cover_sz = 320.0f32.min((body_h - 110.0).max(200.0));
    let cover_y_rest = body_top_rest + ((body_h - cover_sz - 104.0) * 0.46).max(8.0);
    let cover_r = RectF::new(left_x, cover_y_rest, cover_sz, cover_sz);
    state.rect_imm_cover = Some(cover_r);

    if imm_content_a <= 0.01 {
        return;
    }

    let slide_y = (1.0 - imm_content_a) * 28.0;
    let np = state.snap.now_playing.clone();
    let hide_cover = state.artwork_flight.as_ref().is_some_and(|f| {
        matches!(
            f.target,
            FlightTarget::ImmersiveCover | FlightTarget::DockCover | FlightTarget::CinemaCover
        )
    });
    if !hide_cover {
        let cr_draw = RectF::new(cover_r.x, cover_r.y + slide_y, cover_r.w, cover_r.h);
        gpu.draw_directional_shadow(
            cr_draw,
            18.0,
            1.05,
            pal.is_light,
            Some(pal.accent_solid_rgb),
            imm_content_a,
        );
        draw_song_cover(gpu, state, pal, cr_draw, 18.0, imm_content_a);
    }

    let title = np
        .as_ref()
        .map(|t| t.title.as_str())
        .unwrap_or("尚未播放");
    let artist = np.as_ref().map(|t| t.artist.as_str()).unwrap_or("");
    let album = np.as_ref().map(|t| t.album.as_str()).unwrap_or("");
    let mut tp = pal.text_primary;
    tp.a *= imm_content_a;
    let mut ts = pal.text_secondary;
    ts.a *= imm_content_a;
    let mut ac = pal.accent_ink;
    ac.a *= imm_content_a;

    let has_np = np.is_some();
    let title_w = if has_np { (cover_sz - 64.0).max(120.0) } else { cover_sz };
    let title_r = RectF::new(left_x, cover_r.bottom() + 18.0 + slide_y, title_w, 30.0);
    let swap = text_swap(state);
    swap.draw_old(gpu, state, |s| &s.title, title_r, 22.0, 700, tp);
    draw_selectable_text(
        gpu,
        state,
        pal,
        frame,
        "imm:title",
        title,
        swap.rect(title_r),
        22.0,
        700,
        swap.color(tp),
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
    );
    if let Some(ref cur_tr) = np {
        let more_r = RectF::new(left_x + cover_sz - 28.0, cover_r.bottom() + 20.0 + slide_y, 28.0, 28.0);
        let love_r = RectF::new(more_r.x - 32.0, cover_r.bottom() + 20.0 + slide_y, 28.0, 28.0);
        if love_r.contains(state.mouse_x, state.mouse_y) {
            gpu.fill_squircle(love_r, 14.0, pal.hover_wash);
        }
        gpu.set_brush(if state.is_loved {
            color_rgba(HEART_PINK, imm_content_a)
        } else {
            ts
        });
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            if state.is_loved { Icon::HeartFilled } else { Icon::Heart },
            love_r.x + 14.0,
            love_r.y + 14.0,
            15.5,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(love_r, UiAction::ToggleLove, true);

        if more_r.contains(state.mouse_x, state.mouse_y) {
            gpu.fill_squircle(more_r, 14.0, pal.hover_wash);
        }
        gpu.set_brush(ts);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            Icon::More,
            more_r.x + 14.0,
            more_r.y + 14.0,
            15.5,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(
            more_r,
            UiAction::OpenTrackMenu(cur_tr.clone(), more_r.right(), more_r.bottom() + 6.0, TrackOrigin::None),
            true,
        );
    }
    if !artist.is_empty() {
        let art_txt_r = RectF::new(left_x, cover_r.bottom() + 50.0 + slide_y, cover_sz, 22.0);
        let art_hov = art_txt_r.contains(state.mouse_x, state.mouse_y);
        swap.draw_old(gpu, state, |s| &s.artist, art_txt_r, 15.0, 500, ac);
        draw_selectable_text(
            gpu,
            state,
            pal,
            frame,
            "imm:artist",
            artist,
            swap.rect(art_txt_r),
            15.0,
            if art_hov { 600 } else { 500 },
            swap.color(if art_hov { tp } else { ac }),
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        frame.push_hit(
            art_txt_r,
            UiAction::OpenArtist {
                name: artist.to_string(),
                id: None,
            },
            true,
        );
    }
    if !album.is_empty() {
        let alb_r = RectF::new(left_x, cover_r.bottom() + 74.0 + slide_y, cover_sz, 20.0);
        swap.draw_old(gpu, state, |s| &s.album, alb_r, 13.0, 400, ts);
        draw_selectable_text(
            gpu,
            state,
            pal,
            frame,
            "imm:album",
            album,
            swap.rect(alb_r),
            13.0,
            400,
            swap.color(ts),
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
    }

    // Separate Lyrics Source Pill & Direct Translation Toggle Button (Immersive Mode)
    if has_np {
        let pill_y = cover_r.bottom() + if album.is_empty() { 78.0 } else { 102.0 } + slide_y;
        let src_disp = if state.lyrics_source_pref == LyricsSourcePref::Auto {
            if state.lyrics_source.is_empty() {
                "歌詞：自動最佳 ▾".to_string()
            } else {
                format!("歌詞：{} ▾", state.lyrics_source)
            }
        } else {
            format!("歌詞：{} ▾", state.lyrics_source_pref.label())
        };
        let tr_on = state.settings.lyrics_translation;
        let tr_disp = if !tr_on {
            "翻譯：關".to_string()
        } else if !state.translation_source.is_empty() {
            format!("翻譯：{}", state.translation_source)
        } else {
            "翻譯：開".to_string()
        };
        let gap = 8.0f32;
        let total_avail = cover_sz.max(250.0);
        let tr_w = (gpu.measure_text(&tr_disp, 11.5, if tr_on { 600 } else { 500 }) + 24.0)
            .min(total_avail * 0.5);
        let pw = (gpu.measure_text(&src_disp, 11.5, 500) + 38.0).min(total_avail - tr_w - gap);
        let pr = RectF::new(left_x, pill_y, pw, 26.0);
        let hov = pr.contains(state.mouse_x, state.mouse_y) || state.lyrics_source_menu.is_some();
        gpu.fill_squircle(
            pr,
            13.0,
            color_rgba(
                if pal.is_light { 0x0f172a } else { 0xffffff },
                (if hov { 0.14 } else { 0.08 }) * imm_content_a,
            ),
        );
        gpu.stroke_squircle(
            pr,
            13.0,
            color_rgba(
                if pal.is_light { 0x0f172a } else { 0xffffff },
                (if hov { 0.28 } else { 0.14 }) * imm_content_a,
            ),
            1.0,
        );
        gpu.set_brush(if hov { tp } else { ts });
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            Icon::Lyrics,
            pr.x + 14.0,
            pr.y + 13.0,
            12.5,
            &gpu.brush.clone().into(),
        );
        gpu.draw_text(
            &src_disp,
            RectF::new(pr.x + 26.0, pr.y, pr.w - 38.0, pr.h),
            11.5,
            500,
            if hov { tp } else { ts },
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        frame.push_hit(
            pr,
            UiAction::ToggleLyricsSourceMenu(pr.x, pr.bottom() + 6.0, false),
            true,
        );

        let tr_r = RectF::new(pr.right() + gap, pill_y, tr_w, 26.0);
        let tr_hov = tr_r.contains(state.mouse_x, state.mouse_y);
        let [ar, ag, ab] = pal.accent_solid_rgb;
        let tr_bg = if tr_on {
            D2D1_COLOR_F { r: ar, g: ag, b: ab, a: (if tr_hov { 0.30 } else { 0.18 }) * imm_content_a }
        } else {
            color_rgba(
                if pal.is_light { 0x0f172a } else { 0xffffff },
                (if tr_hov { 0.14 } else { 0.08 }) * imm_content_a,
            )
        };
        let tr_bd = if tr_on {
            D2D1_COLOR_F { r: ar, g: ag, b: ab, a: (if tr_hov { 0.62 } else { 0.38 }) * imm_content_a }
        } else {
            color_rgba(
                if pal.is_light { 0x0f172a } else { 0xffffff },
                (if tr_hov { 0.28 } else { 0.14 }) * imm_content_a,
            )
        };
        gpu.fill_squircle(tr_r, 13.0, tr_bg);
        gpu.stroke_squircle(tr_r, 13.0, tr_bd, 1.0);
        gpu.draw_text(
            &tr_disp,
            RectF::new(tr_r.x + 8.0, tr_r.y, tr_r.w - 16.0, tr_r.h),
            11.5,
            if tr_on { 600 } else { 500 },
            if tr_on || tr_hov { tp } else { ts },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(tr_r, UiAction::ToggleLyricsTranslation, true);
    }

    // Right column: Hardware-Blurred Spring1D Flowing Lyrics / Queue
    let right_x = cover_r.right() + 48.0;
    let right_r = RectF::new(
        right_x,
        stage.y + 68.0 + slide_y * 1.7,
        (stage.right() - 32.0 - right_x).max(200.0),
        (stage.h - 170.0).max(200.0),
    );
    render_lyrics_or_queue(gpu, state, pal, right_r, false, imm_content_a, frame);
}

pub(super) fn render_immersive_glass_chrome(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    stage: RectF,
    frame: &mut UiFrame,
) {
    // Elastic Sliding Segmented Liquid Glass Pill (`即時歌詞 | 待播清單`)
    let track_r = RectF::new(stage.x + 36.0, stage.y + 20.0, 176.0, 34.0);
    gpu.draw_liquid_glass(GlassParams {
        rect: track_r,
        radius: 17.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.45 } else { 0.50 },
        refraction_px: 8.0,
        dispersion_px: 1.0,
        accent_rgb: pal.accent_solid_rgb,
        accent_mix: 0.15,
        extra_glow: 0.0,
    });

    let pill_w = 82.0f32;
    let pill_x = track_r.x + 4.0 + state.imm_tab_pill_anim * (pill_w + 4.0);
    let active_pill = RectF::new(pill_x, track_r.y + 4.0, pill_w, 26.0);
    gpu.fill_squircle(
        active_pill,
        13.0,
        // The light glass track is itself near-white, so the selection has to be darker than it.
        if pal.is_light { color_rgba(0x11141c, 0.12) } else { color_rgba(0xffffff, 0.20) },
    );

    let r_lyr = RectF::new(track_r.x + 4.0, track_r.y + 4.0, pill_w, 26.0);
    let r_que = RectF::new(track_r.x + 4.0 + pill_w + 4.0, track_r.y + 4.0, pill_w, 26.0);
    gpu.draw_text(
        "即時歌詞",
        r_lyr,
        12.5,
        600,
        if state.immersive_tab == ImmersiveTab::Lyrics { pal.text_primary } else { pal.text_secondary },
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    gpu.draw_text(
        "待播清單",
        r_que,
        12.5,
        600,
        if state.immersive_tab == ImmersiveTab::Queue { pal.text_primary } else { pal.text_secondary },
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(r_lyr, UiAction::SetImmersiveTab(ImmersiveTab::Lyrics), true);
    frame.push_hit(r_que, UiAction::SetImmersiveTab(ImmersiveTab::Queue), true);

    let caption_r = RectF::new(track_r.right() + 12.0, track_r.y, 108.0, 34.0);
    if caption_r.right() < stage.right() - 122.0 {
        let on = state.settings.desktop_lyrics;
        let hov = caption_r.contains(state.mouse_x, state.mouse_y);
        let back = if on {
            pal.accent_soft
        } else if hov {
            pal.hover_wash
        } else {
            pal.input_bg
        };
        gpu.fill_squircle(caption_r, 17.0, back);
        gpu.draw_text(
            if on { "收起桌面歌詞" } else { "桌面歌詞" },
            caption_r,
            12.5,
            600,
            if on { pal.accent_ink } else { pal.text_secondary },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(caption_r, UiAction::ToggleDesktopLyrics, true);
    }

    // Top-right Cinema Expand & Collapse Liquid Glass Circles
    let btn_close = RectF::new(stage.right() - 70.0, stage.y + 20.0, 34.0, 34.0);
    let btn_cin = RectF::new(btn_close.x - 42.0, stage.y + 20.0, 34.0, 34.0);
    for (r, ic, act) in [
        (btn_cin, Icon::Expand, UiAction::SetCinema(true)),
        (btn_close, Icon::Down, UiAction::SetImmersive(false)),
    ] {
        let hov = r.contains(state.mouse_x, state.mouse_y);
        gpu.draw_liquid_glass(GlassParams {
            rect: r,
            radius: 17.0,
            is_light: pal.is_light,
            tint_rgb: pal.glass_tint_rgb,
            tint_strength: if pal.is_light { 0.45 } else { 0.50 },
            refraction_px: 8.0,
            dispersion_px: 1.0,
            accent_rgb: pal.accent_solid_rgb,
            accent_mix: 0.15,
            extra_glow: if hov { 0.3 } else { 0.0 },
        });
        gpu.begin_d2d();
        gpu.set_brush(pal.text_primary);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            ic,
            r.x + 17.0,
            r.y + 17.0,
            15.0,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(r, act, true);
    }
}

// ---- Edge-to-Edge Full-Screen Cinema Mode Overlay (Mainline Nyx Canonical Cinema Layout) ----

pub(super) fn render_cinema_overlay(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    (panel, panel_r, veil_a): (RectF, f32, f32),
    frame: &mut UiFrame,
) {
    let (w, h) = (gpu.width_dip(), gpu.height_dip());
    let cin_t = smoothstep01((state.cinema_anim - 0.24) / 0.62);
    let drift = (1.0 - cin_t) * 28.0;
    let mx = state.mouse_x;
    let my = state.mouse_y;
    let full = RectF::new(0.0, 0.0, w, h);
    let veil = if pal.is_light {
        color_rgba(0xf8faff, 0.44 * veil_a)
    } else {
        color_rgba(0x090a10, 0.24 * veil_a)
    };
    gpu.fill_squircle(panel, panel_r, veil);

    // Always pre-compute exact resting Cinema cover rect on frame 0 so CinemaCover FLIP lands pixel-exact!
    let coll = state.cinema_collapse_anim;
    let deck_w = 396.0f32.min((w * 0.36).max(300.0));
    let body_w = (w - 112.0).min(1300.0);
    let body_x = (w - body_w) * 0.5;
    let rest_x = lerp(body_x, (w - deck_w) * 0.5, coll);
    let deck_h = deck_w + 236.0;
    let top_y = ((h - deck_h) * 0.5 + 10.0).max(52.0);
    let cov_r = RectF::new(rest_x, top_y, deck_w, deck_w);
    state.rect_cin_cover = Some(cov_r);
    // While the panel opens, the controls travel along with the flying cover.
    let left_x = rest_x + panel.x;

    if cin_t <= 0.01 {
        return;
    }
    frame.push_hit(full, UiAction::Occlude, false);

    let hide_cov = state.artwork_flight.as_ref().is_some_and(|f| {
        matches!(
            f.target,
            FlightTarget::CinemaCover | FlightTarget::ImmersiveCover | FlightTarget::DockCover
        )
    });
    if !hide_cov {
        gpu.draw_directional_shadow(
            cov_r,
            16.0,
            1.22,
            pal.is_light,
            Some(pal.accent_solid_rgb),
            cin_t,
        );
        draw_song_cover(gpu, state, pal, cov_r, 16.0, cin_t);
    }

    // Meta Row: Title/Artist left + [+] [Heart] [...] right
    let np = state.snap.now_playing.as_ref();
    let title = np.map(|t| t.title.as_str()).unwrap_or("尚未播放");
    let artist = np.map(|t| t.artist.as_str()).unwrap_or("");
    let album = np.map(|t| t.album.as_str()).unwrap_or("");
    let meta_y = cov_r.bottom() + 18.0 + drift;
    let mut tp = pal.text_primary;
    tp.a *= cin_t;
    let mut ts = pal.text_secondary;
    ts.a *= cin_t;
    let mut tm = pal.text_muted;
    tm.a *= cin_t;

    let cin_title_r = RectF::new(left_x, meta_y, deck_w - 92.0, 24.0);
    let cin_artist_r = RectF::new(left_x, meta_y + 24.0, deck_w - 92.0, 20.0);
    let cin_artist_hov = !artist.is_empty() && cin_artist_r.contains(mx, my);
    let swap = text_swap(state);
    swap.draw_old(gpu, state, |s| &s.title, cin_title_r, 17.5, 700, tp);
    swap.draw_old(gpu, state, |s| &s.artist, cin_artist_r, 13.5, 400, ts);
    draw_selectable_text(
        gpu,
        state,
        pal,
        frame,
        "cin:title",
        title,
        swap.rect(cin_title_r),
        17.5,
        700,
        swap.color(tp),
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
    );
    if !artist.is_empty() {
        let mut cin_ac = pal.accent_ink;
        cin_ac.a *= cin_t;
        draw_selectable_text(
            gpu,
            state,
            pal,
            frame,
            "cin:artist",
            artist,
            swap.rect(cin_artist_r),
            13.5,
            if cin_artist_hov { 600 } else { 400 },
            swap.color(if cin_artist_hov { cin_ac } else { ts }),
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        frame.push_hit(
            cin_artist_r,
            UiAction::OpenArtist {
                name: artist.to_string(),
                id: None,
            },
            true,
        );
    }
    let love_r = RectF::new(left_x + deck_w - 60.0, meta_y + 8.0, 28.0, 28.0);
    let more_r = RectF::new(left_x + deck_w - 28.0, meta_y + 8.0, 28.0, 28.0);
    if love_r.contains(mx, my) {
        gpu.fill_squircle(love_r, 14.0, pal.hover_wash);
    }
    gpu.set_brush(if state.is_loved { color_rgba(HEART_PINK, cin_t) } else { ts });
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        if state.is_loved { Icon::HeartFilled } else { Icon::Heart },
        love_r.x + 14.0,
        love_r.y + 14.0,
        15.0,
        &gpu.brush.clone().into(),
    );
    frame.push_hit(love_r, UiAction::ToggleLove, true);
    if more_r.contains(mx, my) {
        gpu.fill_squircle(more_r, 14.0, pal.hover_wash);
    }
    gpu.set_brush(ts);
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        Icon::More,
        more_r.x + 14.0,
        more_r.y + 14.0,
        15.0,
        &gpu.brush.clone().into(),
    );
    if let Some(cur_tr) = np.cloned() {
        frame.push_hit(
            more_r,
            UiAction::OpenTrackMenu(cur_tr, more_r.right(), more_r.bottom() + 6.0, TrackOrigin::None),
            true,
        );
    }

    // Cinema Scrubber + Time / Album / Remaining (`tnum`)
    let pos = state.smooth_position_sec();
    let dur = state.snap.duration_sec;
    let pct = if dur > 0.0 { (pos / dur).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let seek_r = RectF::new(left_x, meta_y + 58.0, deck_w, 18.0);
    state.rect_cin_seek = Some(seek_r);
    draw_slider(
        gpu,
        seek_r,
        pct,
        4.5,
        12.0,
        pal.slider_track,
        pal.slider_fill,
        pal.play_knob,
        seek_r.contains(mx, my) || state.drag_target == DragTarget::CinemaSeek,
    );
    frame.push_hit(seek_r, UiAction::StartDrag(DragTarget::CinemaSeek), true);
    seek_hint(gpu, state, pal, seek_r, DragTarget::CinemaSeek);

    let time_y = seek_r.bottom() + 2.0;
    gpu.draw_text(
        &format_time(pos),
        RectF::new(left_x, time_y, 44.0, 16.0),
        11.0,
        400,
        tm,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        true,
    );
    gpu.draw_text(
        album,
        RectF::new(left_x + 48.0, time_y, deck_w - 96.0, 16.0),
        11.5,
        500,
        tm,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    let rem_str = if state.show_remaining_time && dur > 0.0 {
        format!("-{}", format_time((dur - pos).max(0.0)))
    } else {
        format_time(dur)
    };
    let rem_r = RectF::new(left_x + deck_w - 44.0, time_y, 44.0, 16.0);
    gpu.draw_text(
        &rem_str,
        rem_r,
        11.0,
        400,
        tm,
        false,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        true,
    );
    frame.push_hit(rem_r, UiAction::ToggleTimeMode, true);

    // Transport Row
    let tr_y = time_y + 42.0;
    let cx = left_x + deck_w * 0.5;
    let play_scale = state.play_press_spring.pos;
    for (bx, bsz, ic, isz, lit, act) in [
        (left_x + 24.0, 34.0, Icon::Shuffle, 16.0, state.snap.shuffle_mode > 0, UiAction::ToggleShuffle),
        (cx - 72.0, 38.0, Icon::Prev, 22.0, false, UiAction::Prev),
        (
            cx,
            46.0,
            if state.snap.playing { Icon::Pause } else { Icon::Play },
            28.0 * play_scale,
            false,
            UiAction::TogglePlay,
        ),
        (cx + 72.0, 38.0, Icon::Next, 22.0, false, UiAction::Next),
        (
            left_x + deck_w - 24.0,
            34.0,
            if state.snap.repeat_mode == 1 { Icon::RepeatOne } else { Icon::Repeat },
            16.0,
            state.snap.repeat_mode > 0,
            UiAction::CycleRepeat,
        ),
    ] {
        let br = RectF::new(bx - bsz * 0.5, tr_y - bsz * 0.5, bsz, bsz);
        if br.contains(mx, my) {
            gpu.fill_squircle(br, 10.0, pal.hover_wash);
        } else if lit {
            gpu.fill_squircle(br, 10.0, color_rgba(0xffffff, 0.14 * cin_t));
        }
        let col = if lit { pal.accent_ink } else { tp };
        gpu.set_brush(col);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            ic,
            bx,
            tr_y,
            isz,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(br, act, true);
    }

    // Volume Row
    let vol_y = tr_y + 38.0;
    let vol_pct = state.snap.volume.clamp(0.0, 1.0) as f32;
    let vol_r = RectF::new(left_x + 28.0, vol_y, deck_w - 56.0, 18.0);
    state.rect_cin_vol = Some(vol_r);
    gpu.set_brush(tm);
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        if vol_pct <= 0.01 { Icon::VolumeMute } else { Icon::VolumeLow },
        left_x + 10.0,
        vol_y + 9.0,
        14.0,
        &gpu.brush.clone().into(),
    );
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        Icon::VolumeHigh,
        left_x + deck_w - 10.0,
        vol_y + 9.0,
        14.0,
        &gpu.brush.clone().into(),
    );
    draw_slider(
        gpu,
        vol_r,
        vol_pct,
        4.0,
        11.0,
        pal.slider_track,
        pal.slider_fill,
        pal.play_knob,
        vol_r.contains(mx, my) || state.drag_target == DragTarget::CinemaVol,
    );
    frame.push_hit(vol_r, UiAction::StartDrag(DragTarget::CinemaVol), true);

    // Bottom Audio Device + Queue/Lyrics Panel Toggle Row
    let foot_y = vol_y + 34.0;
    let is_sp = state.active_platform == ActivePlatform::Spotify;
    let dev_r = RectF::new(left_x, foot_y, (deck_w - 82.0).max(120.0), 28.0);
    let dev_hov = is_sp && dev_r.contains(mx, my);
    if dev_hov {
        gpu.fill_squircle(dev_r, 8.0, color_rgba(SPOTIFY_GREEN, 0.16 * cin_t));
    }
    let dev_ic = if state.audio_device.kind == "headphones" && !is_sp {
        Icon::Headphones
    } else {
        Icon::Speaker
    };
    let dev_col = if is_sp {
        let green = if pal.is_light { 0x0d5c2b } else { SPOTIFY_GREEN };
        color_rgba(green, (if dev_hov { 1.0 } else { 0.85 }) * cin_t)
    } else {
        tm
    };
    gpu.set_brush(dev_col);
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        dev_ic,
        left_x + 10.0,
        foot_y + 14.0,
        14.0,
        &gpu.brush.clone().into(),
    );
    let dev_lbl_owned: String;
    let dev_lbl = if is_sp {
        let name = state
            .spotify_active_device
            .as_ref()
            .map(|d| d.name.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("選擇播放裝置");
        dev_lbl_owned = format!("Spotify Connect · {name} ▾");
        dev_lbl_owned.as_str()
    } else if state.audio_device.name.is_empty() {
        "系統音訊輸出"
    } else {
        state.audio_device.name.as_str()
    };
    gpu.draw_text(
        dev_lbl,
        RectF::new(left_x + 24.0, foot_y, deck_w - 106.0, 28.0),
        12.0,
        if is_sp { 600 } else { 400 },
        if is_sp { dev_col } else { tm },
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    if is_sp && spotify_api::is_authorized() {
        frame.push_hit(dev_r, UiAction::ToggleSpotifyDeviceMenu, true);
    }
    let b_lyr = RectF::new(left_x + deck_w - 32.0, foot_y, 32.0, 28.0);
    let b_que = RectF::new(b_lyr.x - 38.0, foot_y, 32.0, 28.0);
    for (r, ic, tab) in [
        (b_que, Icon::Queue, ImmersiveTab::Queue),
        (b_lyr, Icon::Lyrics, ImmersiveTab::Lyrics),
    ] {
        let active = !state.cinema_right_collapsed && state.immersive_tab == tab;
        if active {
            let wash = if pal.is_light { color_rgba(0x11141c, 0.12 * cin_t) } else { color_rgba(0xffffff, 0.16 * cin_t) };
            gpu.fill_squircle(r, 8.0, wash);
        } else if r.contains(mx, my) {
            gpu.fill_squircle(r, 8.0, pal.hover_wash);
        }
        gpu.set_brush(if active { tp } else { tm });
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            ic,
            r.x + 16.0,
            r.y + 14.0,
            15.0,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(r, UiAction::ToggleCinemaPanel(tab), true);
    }

    // Right Column: Full-Height Hardware-Blurred Spring1D Lyrics / Queue
    let right_op = ((1.0 - coll * 1.45).clamp(0.0, 1.0)) * cin_t;
    if right_op > 0.02 {
        let rx = rest_x + deck_w + 64.0;
        let rw = (body_x + body_w - rx).max(200.0);
        let right_r = RectF::new(rx, 58.0 + drift * 1.6, rw, (h - 90.0).max(200.0));
        render_lyrics_or_queue(gpu, state, pal, right_r, true, right_op, frame);
    }

    // Bottom-right corner Lyrics Source Pill & Direct Translation Toggle Button (Full-Screen Cinema Mode)
    if state.snap.now_playing.is_some() && cin_t > 0.15 {
        let tr_on = state.settings.lyrics_translation;
        let tr_disp = if !tr_on {
            "翻譯：關".to_string()
        } else if !state.translation_source.is_empty() {
            format!("翻譯：{}", state.translation_source)
        } else {
            "翻譯：開".to_string()
        };
        let tr_w =
            (gpu.measure_text(&tr_disp, 11.5, if tr_on { 600 } else { 500 }) + 24.0).min(200.0);
        let tr_r = RectF::new(w - tr_w - 26.0, h - 44.0, tr_w, 28.0);
        let tr_hov = tr_r.contains(mx, my);
        let [ar, ag, ab] = pal.accent_solid_rgb;
        let tr_bg = if tr_on {
            D2D1_COLOR_F { r: ar, g: ag, b: ab, a: (if tr_hov { 0.36 } else { 0.24 }) * cin_t }
        } else {
            color_rgba(
                if pal.is_light { 0xffffff } else { 0x0f1119 },
                (if tr_hov { 0.46 } else { 0.30 }) * cin_t,
            )
        };
        let tr_bd = if tr_on {
            D2D1_COLOR_F { r: ar, g: ag, b: ab, a: (if tr_hov { 0.68 } else { 0.44 }) * cin_t }
        } else {
            color_rgba(
                if pal.is_light { 0x0f172a } else { 0xffffff },
                (if tr_hov { 0.30 } else { 0.16 }) * cin_t,
            )
        };
        gpu.fill_squircle(tr_r, 14.0, tr_bg);
        gpu.stroke_squircle(tr_r, 14.0, tr_bd, 1.0);
        gpu.draw_text(
            &tr_disp,
            RectF::new(tr_r.x + 8.0, tr_r.y, tr_r.w - 16.0, tr_r.h),
            11.5,
            if tr_on { 600 } else { 500 },
            if tr_on || tr_hov { tp } else { ts },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(tr_r, UiAction::ToggleLyricsTranslation, true);

        let src_disp = if state.lyrics_source_pref == LyricsSourcePref::Auto {
            if state.lyrics_source.is_empty() {
                "歌詞：自動最佳 ▾".to_string()
            } else {
                format!("歌詞：{} ▾", state.lyrics_source)
            }
        } else {
            format!("歌詞：{} ▾", state.lyrics_source_pref.label())
        };
        let pw = (gpu.measure_text(&src_disp, 11.5, 500) + 38.0).min(250.0);
        let pr = RectF::new(tr_r.x - pw - 8.0, h - 44.0, pw, 28.0);
        let hov = pr.contains(mx, my) || state.lyrics_source_menu.is_some();
        gpu.fill_squircle(
            pr,
            14.0,
            color_rgba(
                if pal.is_light { 0xffffff } else { 0x0f1119 },
                (if hov { 0.46 } else { 0.30 }) * cin_t,
            ),
        );
        gpu.stroke_squircle(
            pr,
            14.0,
            color_rgba(
                if pal.is_light { 0x0f172a } else { 0xffffff },
                (if hov { 0.30 } else { 0.16 }) * cin_t,
            ),
            1.0,
        );
        gpu.set_brush(if hov { tp } else { ts });
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            Icon::Lyrics,
            pr.x + 14.0,
            pr.y + 14.0,
            12.5,
            &gpu.brush.clone().into(),
        );
        gpu.draw_text(
            &src_disp,
            RectF::new(pr.x + 26.0, pr.y, pr.w - 38.0, pr.h),
            11.5,
            500,
            if hov { tp } else { ts },
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        frame.push_hit(
            pr,
            UiAction::ToggleLyricsSourceMenu(pr.right(), pr.y - 6.0, true),
            true,
        );
    }

    // Cinema Topbar rendered LAST (highest z-order!) so scrolled lyrics can NEVER cover or block clicks!
    let topbar_r = RectF::new(0.0, 0.0, w, 46.0);
    frame.push_hit(topbar_r, UiAction::Occlude, false);
    frame.drag_caption_rect = RectF::new(0.0, 0.0, w - 160.0, 46.0);
    let handle_r = RectF::new(w * 0.5 - 24.0, 16.0, 48.0, 6.0);
    let handle_hit = handle_r.inset(-14.0, -12.0);
    gpu.fill_squircle(
        handle_r,
        3.0,
        color_rgba(
            if pal.is_light { 0x0f172a } else { 0xffffff },
            if handle_hit.contains(mx, my) { 0.62 * cin_t } else { 0.32 * cin_t },
        ),
    );
    frame.push_hit(handle_hit, UiAction::SetCinema(false), true);

    let mut rx = w - 12.0;
    for (ic, act, is_close) in [
        (Icon::WinClose, UiAction::WinClose, true),
        (Icon::WinMax, UiAction::WinMax, false),
        (Icon::WinMin, UiAction::WinMin, false),
        (Icon::Down, UiAction::SetCinema(false), false),
    ] {
        rx -= 32.0;
        let br = RectF::new(rx, 8.0, 30.0, 28.0);
        let hov = br.contains(mx, my);
        if hov {
            gpu.fill_squircle(
                br,
                8.0,
                if is_close { color_rgba(0xe81123, 0.95) } else { pal.hover_wash },
            );
        }
        let mut c = if hov && is_close { color_rgba(0xffffff, 1.0) } else { pal.text_secondary };
        c.a *= cin_t;
        gpu.set_brush(c);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            ic,
            br.x + 15.0,
            br.y + 14.0,
            13.0,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(br, act, true);
        rx -= 4.0;
    }
}

// ---- AM-Light Hardware-Blurred Spring1D Flowing Lyrics & Queue Panel ----

pub(super) fn render_lyrics_or_queue(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    area: RectF,
    cinema: bool,
    panel_alpha: f32,
    frame: &mut UiFrame,
) {
    let current = state.immersive_tab;
    if pal.flat {
        render_song_tab(gpu, state, pal, current, area, cinema, panel_alpha, frame);
        return;
    }
    // The two sit side by side, in the order of their buttons, and slide past each other.
    let t = state.imm_tab_pill_anim.clamp(0.0, 1.0);
    let arrived = state.lyrics_track.sample(Instant::now());
    let lyrics = (smoothstep01(1.0 - t / 0.55) * arrived, -44.0 * t, 18.0 * (1.0 - arrived));
    let queue = (smoothstep01((t - 0.30) / 0.60), 44.0 * (1.0 - t), 0.0);
    for (tab, (a, dx, dy)) in [(ImmersiveTab::Lyrics, lyrics), (ImmersiveTab::Queue, queue)] {
        if a > 0.01 {
            let moved = RectF::new(area.x + dx, area.y + dy, area.w, area.h);
            let mut leaving = UiFrame::default();
            let target = if tab == current { &mut *frame } else { &mut leaving };
            render_song_tab(gpu, state, pal, tab, moved, cinema, panel_alpha * a, target);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_song_tab(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    tab: ImmersiveTab,
    area: RectF,
    cinema: bool,
    panel_alpha: f32,
    frame: &mut UiFrame,
) {
    frame.lyrics_rect = area;
    let mx = state.mouse_x;
    let my = state.mouse_y;

    gpu.push_clip(RectF::new(
        area.x - 18.0,
        area.y,
        area.w + 28.0,
        area.h,
    ));

    match tab {
        ImmersiveTab::Lyrics => {
            if state.lyrics_loading {
                let mut tm = pal.text_muted;
                tm.a *= panel_alpha;
                gpu.draw_text(
                    "正在載入同步歌詞…",
                    RectF::new(area.x, area.y + 60.0, area.w, 30.0),
                    16.0,
                    500,
                    tm,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
            } else if state.lyrics_lines.is_empty() {
                let mut tm = pal.text_muted;
                tm.a *= panel_alpha;
                gpu.draw_text(
                    "此歌曲目前沒有提供歌詞",
                    RectF::new(area.x, area.y + 60.0, area.w, 30.0),
                    16.0,
                    500,
                    tm,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
            } else {
                // Active singing line blooms cleanly larger (~1.38x) than inactive lines with zero re-wrap jitter!
                let mut font_px = (state.settings.lyrics_size * if cinema { 1.36 } else { 1.28 })
                    .round()
                    .clamp(28.0, 50.0);
                if pal.flat {
                    // The column beside the moon can be small. Keep about eleven characters a line
                    // and the lines before and after in view.
                    let fits = (area.w / 12.0).min(area.h / 10.0).round();
                    font_px = font_px.min(fits.max(24.0));
                }
                let inactive_scale = 0.84f32;
                let max_w = (area.w - 28.0).max(160.0);
                let pos_ms = state.lyrics_pos_ms();
                let offset_ms = state.lyrics_offset_ms();
                let active_idx = state.current_active_lyric_idx();

                // Measure total & active line target Y for AM-Light Spring1D auto-scroll (user-selected viewport anchor)
                let show_tr = state.settings.lyrics_translation;
                // The translation keeps its size while the line itself grows.
                let [gap, translation, anchor] = state.settings.lyric_layout;
                let tr_px = match translation {
                    1 => (font_px * 0.39).clamp(12.0, 17.0),
                    2 => (font_px * 0.56).clamp(16.0, 26.0),
                    _ => (font_px * 0.46).clamp(13.0, 20.0),
                };
                let focus_y = match anchor {
                    1 => 0.34,
                    2 => 0.50,
                    _ => 0.42,
                };
                let row_gap = match gap {
                    1 => 0.0,
                    2 => 18.0,
                    _ => 6.0,
                };
                let key = (max_w.round() as u32, (font_px * 10.0).round() as u32, show_tr);
                if state.lyric_measure_key != key || state.lyric_heights.len() != state.lyrics_lines.len() {
                    state.lyric_measure_key = key;
                    state.lyric_heights.clear();
                    state.lyric_heights.extend(state.lyrics_lines.iter().map(|line| {
                        let main = gpu
                            .create_lyric_layout(&line.text, max_w, font_px, 700)
                            .map(|(_, _, h)| h)
                            .unwrap_or(font_px * 1.32);
                        let sub = if show_tr && !line.translation.is_empty() {
                            gpu.create_lyric_layout(&line.translation, max_w, tr_px, 500)
                                .map(|(_, _, h)| h)
                                .unwrap_or(tr_px * 1.35)
                                + 6.0
                        } else {
                            0.0
                        };
                        (main, sub)
                    }));
                }
                state.lyric_geometry.clear();
                let mut cur_y = if state.lyrics_lines.iter().any(|line| line.start.is_some()) {
                    (area.h * (focus_y - 0.08)).max(64.0)
                } else {
                    64.0
                };
                let mut active_center_y = None;

                for (i, line) in state.lyrics_lines.iter().enumerate() {
                    let (text_lh, tr_h) = state.lyric_heights[i];
                    let is_active = active_idx == Some(i);
                    let is_hov_prev = state.hovered_lyric_idx == Some(i);
                    let focus = state
                        .lyric_focus_springs
                        .get(i)
                        .map(|s| s.pos.clamp(0.0, 1.0))
                        .unwrap_or(if is_active { 1.0 } else { 0.0 });
                    let use_karaoke = (is_active || focus > 0.25)
                        && state.settings.karaoke_words
                        && line.words.as_ref().is_some_and(|w| !w.is_empty());
                    let base_lh = if use_karaoke {
                        measure_karaoke_height(
                            gpu,
                            line.words.as_deref().unwrap_or(&[]),
                            max_w,
                            font_px,
                        )
                    } else {
                        text_lh
                    };
                    let l_scale = (lerp(inactive_scale, 1.0, focus)
                        + if is_hov_prev && !is_active { 0.05 } else { 0.0 })
                    .clamp(inactive_scale, 1.0);
                    let extra_bg = if line.bg_text.is_empty() {
                        0.0
                    } else {
                        font_px * 0.74 * l_scale
                    };
                    let row_h = base_lh * l_scale + tr_h + extra_bg + lerp(14.0, 26.0, focus);
                    state.lyric_geometry.push([cur_y, row_h, l_scale, base_lh, tr_h]);
                    if is_active {
                        active_center_y = Some(cur_y + row_h * 0.5);
                    }
                    cur_y += row_h + row_gap;
                }
                let total_h = cur_y + (area.h * (0.96 - focus_y)).max(120.0);
                let max_scroll = (total_h - area.h).max(0.0);
                state.lyrics_scroll_max = max_scroll;

                let user_override = state.manual_lyrics_scroll_until.is_some();
                let reading = state.lyrics_reading;
                if !user_override {
                    if let Some(acy) = active_center_y {
                        let desired = (acy - area.h * focus_y).clamp(0.0, max_scroll);
                        if !state.lyrics_scroll_initialized {
                            state.lyrics_scroll_spring.snap(desired);
                            state.lyrics_scroll_initialized = true;
                        } else {
                            state.lyrics_scroll_spring.set_target(desired);
                        }
                    }
                } else {
                    state.lyrics_scroll_spring.target =
                        state.lyrics_scroll_spring.target.clamp(0.0, max_scroll);
                }

                let scroll_y = state.lyrics_scroll_spring.pos.clamp(0.0, max_scroll);
                let mut new_hovered = None;
                let lines_count = state.lyrics_lines.len();

                for i in 0..lines_count {
                    let [line_y, rh, l_scale, base_lh, tr_height] = state.lyric_geometry[i];
                    let y = area.y + line_y - scroll_y;
                    if y + rh < area.y - 30.0 || y > area.bottom() + 30.0 {
                        continue;
                    }

                    let row_r = RectF::new(area.x - 10.0, y - 6.0, max_w + 20.0, rh);
                    let is_hov = area.contains(mx, my) && row_r.contains(mx, my);

                    let is_active = active_idx == Some(i);
                    let dist = active_idx.map(|a| a.abs_diff(i)).unwrap_or(99);
                    let focus = state
                        .lyric_focus_springs
                        .get(i)
                        .map(|s| s.pos.clamp(0.0, 1.0))
                        .unwrap_or(if is_active { 1.0 } else { 0.0 });
                    // The moon style only dims the other lines.
                    let blur_sigma = state
                        .lyric_blur_springs
                        .get(i)
                        .map(|s| if pal.flat || state.settings.crisp_lyrics { 0.0 } else { s.pos.max(0.0) })
                        .unwrap_or(if is_active || is_hov { 0.0 } else { 2.2 });

                    let base_op = match dist {
                        0 => 1.0,
                        1 => 0.68,
                        2 => 0.50,
                        3 => 0.39,
                        _ => 0.30,
                    };
                    let base_op =
                        lerp(base_op, f32::max(base_op, if pal.is_light { 0.78 } else { 0.72 }), reading);
                    // The horizon already ends the moon style's page, so lines fade later there.
                    let (top_fade, bot_fade) = if pal.flat { (24.0, 24.0) } else { (62.0, 86.0) };
                    let top_f = ((y - area.y - 4.0) / top_fade).clamp(0.0, 1.0);
                    let bot_f = ((area.bottom() - (y + rh) - 6.0) / bot_fade).clamp(0.0, 1.0);
                    // Keep long wrapped verses visible through both fades.
                    let edge_f = if rh + top_fade + bot_fade > area.h {
                        smoothstep01(((y + rh - area.y).min(area.bottom() - y) / 48.0).clamp(0.0, 1.0))
                    } else {
                        smoothstep01(top_f) * smoothstep01(bot_f)
                    };
                    let interactive = edge_f * panel_alpha > 0.42 && state.lyrics_lines[i].start.is_some();
                    let is_hov = is_hov && interactive;
                    if is_hov {
                        new_hovered = Some(i);
                        gpu.fill_squircle(row_r, 12.0, pal.scaled(panel_alpha).hover_wash);
                    }
                    let op = lerp_clamped(base_op, 1.0, focus)
                        .max(if is_hov { 0.90 } else { 0.0 })
                        * edge_f
                        * panel_alpha;

                    if op > 0.01 {
                        let line = &state.lyrics_lines[i];
                        let mut text_col = pal.text_primary;
                        text_col.a = op;
                        let need_tf = (l_scale - 1.0).abs() > 0.002;
                        let scale_mat = Matrix3x2 {
                            M11: l_scale,
                            M12: 0.0,
                            M21: 0.0,
                            M22: l_scale,
                            M31: area.x * (1.0 - l_scale),
                            M32: y * (1.0 - l_scale),
                        };

                        if (is_active || focus > 0.25)
                            && state.settings.karaoke_words
                            && line.words.as_ref().is_some_and(|w| !w.is_empty())
                        {
                            let words = line.words.as_deref().unwrap_or(&[]);
                            gpu.begin_d2d();
                            if need_tf {
                                unsafe {
                                    gpu.dc.SetTransform(&scale_mat);
                                }
                            }
                            draw_karaoke_line(
                                gpu,
                                pal,
                                words,
                                pos_ms,
                                area.x,
                                y,
                                max_w,
                                font_px,
                                op,
                            );
                            if need_tf {
                                unsafe {
                                    gpu.dc.SetTransform(&Matrix3x2::identity());
                                }
                            }
                        } else if blur_sigma <= 0.35 || is_active || is_hov {
                            if let Some((layout, _, _)) =
                                gpu.create_lyric_layout(&line.text, max_w, font_px, 700)
                            {
                                gpu.begin_d2d();
                                if need_tf {
                                    unsafe {
                                        gpu.dc.SetTransform(&scale_mat);
                                    }
                                }
                                gpu.set_brush(text_col);
                                unsafe {
                                    gpu.dc.DrawTextLayout(
                                        Vector2 { X: area.x, Y: y },
                                        &layout,
                                        &gpu.brush,
                                        D2D1_DRAW_TEXT_OPTIONS_NO_SNAP
                                            | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                                    );
                                }
                                if need_tf {
                                    unsafe {
                                        gpu.dc.SetTransform(&Matrix3x2::identity());
                                    }
                                }
                            }
                        } else {
                            // TRUE Direct2D Hardware Gaussian-Blurred Cached Bitmap scaled cleanly!
                            let ckey = fnv1a64(
                                &line.text,
                                (max_w.round() as u64) << 16 | (font_px as u64),
                                if pal.is_light { 1 } else { 0 },
                            );
                            gpu.draw_blurred_lyric_line(
                                ckey,
                                &line.text,
                                area.x,
                                y,
                                max_w,
                                font_px,
                                blur_sigma,
                                l_scale,
                                text_col,
                            );
                        }

                        let mut sub_y = y + base_lh * l_scale + 6.0;
                        if show_tr && !line.translation.is_empty() {
                            let mut tr_c = pal.text_primary;
                            tr_c.a = op * lerp(0.68 + 0.18 * focus, 0.84, if is_hov { 1.0 } else { reading });
                            let tr_h = tr_height.max(tr_px * 1.35);
                            if blur_sigma <= 0.35 || is_active || is_hov {
                                if let Some((tr_layout, _, _)) =
                                    gpu.create_lyric_layout(&line.translation, max_w, tr_px, 500)
                                {
                                    gpu.begin_d2d();
                                    gpu.set_brush(tr_c);
                                    unsafe {
                                        gpu.dc.DrawTextLayout(
                                            Vector2 { X: area.x, Y: sub_y },
                                            &tr_layout,
                                            &gpu.brush,
                                            D2D1_DRAW_TEXT_OPTIONS_NO_SNAP
                                                | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                                        );
                                    }
                                }
                            } else {
                                let tkey = fnv1a64(
                                    &line.translation,
                                    ((max_w.round() as u64) << 16 | (tr_px.round() as u64)) ^ 0x5452,
                                    if pal.is_light { 1 } else { 0 },
                                );
                                gpu.draw_blurred_lyric_line(
                                    tkey,
                                    &line.translation,
                                    area.x,
                                    sub_y,
                                    max_w,
                                    tr_px,
                                    (blur_sigma * 0.72).max(0.8),
                                    1.0,
                                    tr_c,
                                );
                            }
                            sub_y += tr_h;
                        }

                        if !line.bg_text.is_empty() {
                            let mut bg_c = pal.text_secondary;
                            bg_c.a *= op * 0.85;
                            let bg_px = (font_px * 0.56 * l_scale).max(13.0);
                            gpu.draw_text(
                                &line.bg_text,
                                RectF::new(area.x, sub_y, max_w, bg_px * 1.35),
                                bg_px,
                                600,
                                bg_c,
                                true,
                                DWRITE_TEXT_ALIGNMENT_LEADING,
                                false,
                            );
                        }
                    }

                    if let Some(ms) = state.lyrics_lines[i].start.filter(|_| interactive) {
                        // Clip lyric hit region strictly to `area` so scrolled rows NEVER bleed over topbar/playbar!
                        let hit_top = row_r.y.max(area.y);
                        let hit_bot = row_r.bottom().min(area.bottom());
                        if hit_bot > hit_top {
                            frame.push_hit(
                                RectF::new(row_r.x, hit_top, (row_r.w - 18.0).max(40.0), hit_bot - hit_top),
                                UiAction::SeekTo(((ms - offset_ms) as f64 / 1000.0).max(0.0)),
                                true,
                            );
                        }
                    }
                }
                state.hovered_lyric_idx = new_hovered;

                // Subtle lyrics source attribution at the bottom of the scroll
                if !state.lyrics_source.is_empty() {
                    let sy = area.y + cur_y + 12.0 - scroll_y;
                    if sy >= area.y && sy <= area.bottom() {
                        let mut sc = pal.text_muted;
                        sc.a *= 0.72 * panel_alpha;
                        gpu.draw_text(
                            &format!("歌詞來源：{}", state.lyrics_source),
                            RectF::new(area.x, sy, max_w, 20.0),
                            11.5,
                            400,
                            sc,
                            false,
                            DWRITE_TEXT_ALIGNMENT_LEADING,
                            false,
                        );
                    }
                }

                // Draggable right-edge scrollbar track & thumb
                if max_scroll > 40.0 {
                    let track_h = (area.h - 48.0).max(40.0);
                    let track_r = RectF::new(area.right() - 14.0, area.y + 24.0, 18.0, track_h);
                    state.rect_lyrics_track = Some(track_r);
                    let sb_active =
                        track_r.contains(mx, my) || state.drag_target == DragTarget::LyricsScroll;
                    let thumb_h = (track_h * (area.h / total_h)).clamp(44.0, 128.0);
                    let frac = (scroll_y / max_scroll).clamp(0.0, 1.0);
                    let ty = track_r.y + frac * (track_h - thumb_h);
                    let bar_rgb = if pal.is_light { 0x0f172a } else { 0xffffff };
                    if sb_active {
                        gpu.fill_squircle(
                            RectF::new(area.right() - 7.0, track_r.y, 7.0, track_h),
                            3.5,
                            color_rgba(bar_rgb, 0.08 * panel_alpha),
                        );
                    }
                    let tw = if sb_active { 7.0 } else { 4.5 };
                    gpu.fill_squircle(
                        RectF::new(area.right() - tw, ty, tw, thumb_h),
                        tw * 0.5,
                        color_rgba(bar_rgb, if sb_active { 0.56 } else { 0.24 } * panel_alpha),
                    );
                    frame.push_hit(track_r, UiAction::StartDrag(DragTarget::LyricsScroll), true);
                } else {
                    state.rect_lyrics_track = None;
                }
                if user_override && active_idx.is_some() && panel_alpha > 0.6 {
                    let b = RectF::new(area.right() - 152.0, area.bottom() - 46.0, 124.0, 34.0);
                    gpu.fill_squircle(b, 17.0, pal.accent_solid);
                    gpu.draw_text(
                        "回到目前歌詞",
                        b,
                        12.5,
                        600,
                        pal.on_accent,
                        false,
                        DWRITE_TEXT_ALIGNMENT_CENTER,
                        false,
                    );
                    frame.push_hit(b, UiAction::FollowLyrics, true);
                }
            }
        }
        ImmersiveTab::Queue => {
            let first = state.first_upcoming_row();
            let upcoming = &state.snap.queue[first..];
            let selecting = state.queue_selection.is_some();
            let total: u64 = upcoming.iter().map(|q| q.track.duration_ms).sum();
            let count = upcoming.len();
            let editable_list = state.can_edit_queue() && count > 0;
            let p = pal.scaled(panel_alpha);
            let mut right = area.right() - 8.;
            let mut tag = |label: &str, width: f32, action: UiAction, enabled: bool| {
                let r = RectF::new(right - width, area.y + 2., width, 31.);
                let hover = enabled && r.contains(mx, my);
                gpu.fill_squircle(r, 12., if hover { p.hover_wash } else { p.input_bg });
                gpu.draw_text(
                    label,
                    r,
                    12.,
                    600,
                    if enabled { p.text_primary } else { p.text_muted },
                    false,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    false,
                );
                if enabled {
                    frame.push_hit(r, action, true);
                }
                right = r.x - 6.;
            };
            let caption = if let Some(s) = &state.queue_selection {
                let n = s.rows.len();
                let bw = ((area.w - 36.) / 4.).clamp(42., 64.);
                tag("取消", bw, UiAction::QueueSelectMode, true);
                tag("移除", bw, UiAction::QueueApply(false), n > 0);
                tag("置前", bw, UiAction::QueueApply(true), n > 0);
                tag(if n == count { "取消全選" } else { "全選" }, bw, UiAction::QueueAll, true);
                format!("已選 {n} 首")
            } else {
                if editable_list {
                    tag("多選", 66., UiAction::QueueSelectMode, true);
                }
                if total > 0 && upcoming.iter().all(|q| q.track.duration_ms > 0) {
                    format!("接下來 {count} 首，共 {}", format_ms(total))
                } else {
                    format!("接下來 {count} 首")
                }
            };
            if right - area.x > 74. {
                gpu.draw_text(
                    &caption,
                    RectF::new(area.x + 10., area.y + 2., right - area.x - 14., 31.),
                    13.,
                    600,
                    p.text_secondary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    true,
                );
            }
            let area = RectF::new(area.x, area.y + 39., area.w, (area.h - 39.).max(1.));
            gpu.push_clip(area);
            let row_h = 54.0f32;
            let qlen = state.snap.queue.len();
            state.queue_scroll_max = ((qlen as f32) * QUEUE_PITCH - area.h + 40.0).max(0.0);
            state.rect_queue_area = Some(area);
            if state.queue_scroll.target > state.queue_scroll_max {
                state.queue_scroll.set_target(state.queue_scroll_max);
            }
            let sy = state.queue_scroll.pos.clamp(0.0, state.queue_scroll_max);
            let queue = state.snap.queue.clone();
            let first_upcoming = state.first_upcoming_row();
            let can_edit = state.can_edit_queue();
            let drag = state.queue_drag.clone();
            let dragged = drag.as_ref().map(|d| d.from).filter(|&i| i < qlen);
            if first_upcoming >= qlen {
                let mut nc = pal.text_muted;
                nc.a *= panel_alpha;
                gpu.draw_text(
                    if qlen == 0 { "待播清單是空的" } else { "後面沒有待播的歌曲了" },
                    RectF::new(
                        area.x + 10.0,
                        area.y + QUEUE_TOP + (qlen as f32) * QUEUE_PITCH - sy,
                        area.w - 22.0,
                        30.0,
                    ),
                    13.0,
                    400,
                    nc,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
            }
            // The dragged row goes last, on top of the others.
            for i in (0..qlen).filter(|&i| Some(i) != dragged).chain(dragged) {
                let q = &queue[i];
                let lifted = Some(i) == dragged;
                let slot_y = area.y + QUEUE_TOP + (i as f32) * QUEUE_PITCH - sy;
                let y = if lifted {
                    state.dragged_row_y().unwrap_or(slot_y)
                } else {
                    let shift = drag.as_ref().and_then(|d| d.shifts.get(i)).copied().unwrap_or(0.0);
                    let settle = state.queue_settle.filter(|s| s.0 == i).map_or(0.0, |s| s.1);
                    slot_y + shift + settle
                };
                let rr = RectF::new(area.x, y, area.w - 12.0, row_h);
                if rr.bottom() < area.y - 20.0 || rr.y > area.bottom() + 20.0 {
                    continue;
                }
                let hov = drag.is_none() && area.contains(mx, my) && rr.contains(mx, my);
                let editable = can_edit && i >= first_upcoming;
                let selected = i >= first_upcoming
                    && state.queue_selection.as_ref().is_some_and(|s| s.rows.contains(&(i - first_upcoming)));
                let meta_w = if rr.w >= 440.0 { 124.0 } else { 0.0 };
                let text_w = rr.w - meta_w - if editable { 142.0 } else { 76.0 };
                if lifted {
                    gpu.draw_directional_shadow(rr, 11.0, 0.8, pal.is_light, None, panel_alpha);
                    gpu.fill_squircle(
                        rr,
                        11.0,
                        if pal.flat {
                            pal.input_bg
                        } else {
                            color_rgba(if pal.is_light { 0xffffff } else { 0x262a36 }, 0.97 * panel_alpha)
                        },
                    );
                    gpu.stroke_squircle(rr, 11.0, pal.border_bright, 1.0);
                } else if q.is_current || selected {
                    gpu.fill_squircle(rr, 11.0, pal.accent_soft);
                } else if hov {
                    gpu.fill_squircle(rr, 11.0, pal.hover_wash);
                }
                let art_u = if !q.track.artwork_small.is_empty() {
                    q.track.artwork_small.as_str()
                } else {
                    q.track.artwork.as_str()
                };
                if !art_u.is_empty() {
                    state.ensure_art_loaded(art_u);
                }
                gpu.draw_squircle_artwork(
                    RectF::new(rr.x + 10.0, rr.y + 7.0, 40.0, 40.0),
                    7.0,
                    art_u,
                    pal.card_bg,
                    panel_alpha,
                );
                let mut tc = if q.is_current { pal.accent_ink } else { pal.text_primary };
                tc.a *= panel_alpha;
                let mut sc = pal.text_secondary;
                sc.a *= panel_alpha;
                gpu.draw_text(
                    &q.track.title,
                    RectF::new(rr.x + 62.0, rr.y + 8.0, text_w, 20.0),
                    13.5,
                    600,
                    tc,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                gpu.draw_text(
                    &q.track.artist,
                    RectF::new(rr.x + 62.0, rr.y + 28.0, text_w, 18.0),
                    12.0,
                    400,
                    sc,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                if meta_w > 0.0 {
                    let dur =
                        if q.track.duration_ms > 0 { format_ms(q.track.duration_ms) } else { String::new() };
                    let meta = if i == first_upcoming { format!("下一首    {dur}") } else { dur };
                    gpu.draw_text(
                        &meta,
                        RectF::new(rr.x + 62.0 + text_w, rr.y, meta_w - 10.0, rr.h),
                        12.0,
                        500,
                        if i == first_upcoming { pal.scaled(panel_alpha).accent_ink } else { sc },
                        false,
                        DWRITE_TEXT_ALIGNMENT_TRAILING,
                        true,
                    );
                }
                let hit_top = rr.y.max(area.y);
                let hit_bot = rr.bottom().min(area.bottom());
                if hit_bot > hit_top {
                    let hr = RectF::new(rr.x, hit_top, rr.w, hit_bot - hit_top);
                    if selecting {
                        if editable {frame.push_hit(hr,UiAction::QueueSelect(i-first_upcoming),true);}
                    } else {
                    frame.push_hit(hr, UiAction::PlayQueueIdx(q.queue_index), true);
                    let origin = if editable {
                        TrackOrigin::Queue(q.queue_index)
                    } else {
                        TrackOrigin::None
                    };
                    frame.push_context(hr, ContextTarget::Track(q.track.clone(), origin));
                    }
                }
                if selecting && editable {
                    let mark = RectF::new(rr.right() - 42., rr.y + 16., 22., 22.);
                    if selected {
                        gpu.fill_squircle(mark, 11., p.accent_solid);
                        gpu.draw_text(
                            "✓",
                            mark,
                            14.,
                            700,
                            p.on_accent,
                            false,
                            DWRITE_TEXT_ALIGNMENT_CENTER,
                            false,
                        );
                    } else {
                        gpu.stroke_squircle(mark, 11., p.text_muted, 1.3);
                    }
                } else if editable {
                    let remove_r = RectF::new(rr.right() - 38.0, rr.y + 12.0, 30.0, 30.0);
                    let grip_r = RectF::new(remove_r.x - 32.0, rr.y + 12.0, 30.0, 30.0);
                    // The grip stays faintly visible, for touch and pen as well.
                    let rest_alpha = if hov || lifted { 1.0 } else { 0.4 };
                    let tool_col = |on: bool| {
                        let mut c = if on { pal.text_primary } else { pal.text_secondary };
                        c.a *= panel_alpha * rest_alpha;
                        c
                    };
                    let on_remove = hov && remove_r.contains(mx, my);
                    let on_grip = lifted || (hov && grip_r.contains(mx, my));
                    for (r, on) in [(remove_r, on_remove), (grip_r, on_grip && !lifted)] {
                        if on {
                            gpu.fill_squircle(r, 9.0, pal.hover_wash);
                        }
                    }
                    for k in 0..3 {
                        gpu.fill_squircle(
                            RectF::new(grip_r.x + 8.0, grip_r.y + 9.5 + (k as f32) * 4.7, 14.0, 1.6),
                            0.8,
                            tool_col(on_grip),
                        );
                    }
                    let visible_grip = grip_r.y >= area.y && grip_r.bottom() <= area.bottom();
                    if !lifted && drag.is_none() && visible_grip {
                        frame.push_hit(grip_r, UiAction::StartQueueDrag(i), true);
                    }
                    if hov {
                        gpu.set_brush(tool_col(on_remove));
                        draw_icon(
                            &gpu.dc,
                            &gpu.d2d_factory,
                            &gpu.round_stroke,
                            Icon::WinClose,
                            remove_r.x + 15.0,
                            remove_r.y + 15.0,
                            11.0,
                            &gpu.brush.clone().into(),
                        );
                        frame.push_hit(
                            remove_r,
                            UiAction::EditQueue(QueueEdit::Remove {
                                index: q.queue_index,
                                id: q.track.effective_id().to_string(),
                            }),
                            true,
                        );
                    }
                }
            }
            gpu.pop_clip();
        }
    }

    gpu.pop_clip();
}

fn measure_karaoke_height(
    gpu: &mut GpuEngine,
    words: &[TimedWord],
    max_w: f32,
    font_px: f32,
) -> f32 {
    let mut cx = 0.0f32;
    let mut cy = 0.0f32;
    let line_step = font_px * 1.32;
    let mut last_lh = line_step;
    for w in words {
        let txt = if cx == 0.0 {
            w.text.trim_start()
        } else {
            w.text.as_str()
        };
        if txt.is_empty() {
            continue;
        }
        let Some((_, word_w, lh)) = gpu.create_lyric_layout(txt, max_w, font_px, 700) else {
            continue;
        };
        if cx > 0.0 && cx + word_w > max_w {
            cx = 0.0;
            cy += line_step;
            let trimmed = w.text.trim_start();
            if let Some((_, tw, tlh)) = gpu.create_lyric_layout(trimmed, max_w, font_px, 700) {
                last_lh = tlh.max(line_step);
                cx += tw;
            }
            continue;
        }
        last_lh = lh.max(line_step);
        cx += word_w;
    }
    cy + last_lh
}

/// Native Apple Music pixel-level intra-glyph horizontal feathered linear gradient karaoke sweep!
/// Smoothly glides a velvety S-curve light edge *inside* every letter & kanji stroke at 240Hz (`NO_SNAP`),
/// preserving 100% native DirectWrite kerning, with smooth asymmetric float & CJK-attenuated frontier glow.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_karaoke_line(
    gpu: &mut GpuEngine,
    pal: Palette,
    words: &[TimedWord],
    pos_ms: i64,
    x0: f32,
    y0: f32,
    max_w: f32,
    font_px: f32,
    line_alpha: f32,
) {
    gpu.begin_d2d();
    let mut cx = x0;
    let mut cy = y0;
    let line_step = font_px * 1.32;
    let pending_a = if pal.is_light { 0.51 } else { 0.43 };
    // Soft feathered light frontier width (~1.05 em for silky Apple Music intra-glyph gradient!)
    let feather_px = (font_px * 1.05).clamp(22.0, 48.0);

    for w in words {
        let st = w.start.unwrap_or(0);
        // Ensure ultra-short kana/syllables still glide cleanly across the strokes instead of popping
        let raw_dur = (w.end.unwrap_or(st + 300) - st).max(115) as f32;
        let raw_prog = (pos_ms - st) as f32 / raw_dur;

        let initial_txt = if (cx - x0).abs() < 0.01 {
            w.text.trim_start()
        } else {
            w.text.as_str()
        };
        if initial_txt.is_empty() {
            continue;
        }
        let Some((mut layout, mut word_w, _)) = gpu.create_lyric_layout(initial_txt, max_w, font_px, 700) else {
            continue;
        };
        if cx > x0 && cx + word_w > x0 + max_w {
            cx = x0;
            cy += line_step;
            let trimmed = w.text.trim_start();
            if trimmed != initial_txt {
                if let Some((l2, w2, _)) = gpu.create_lyric_layout(trimmed, max_w, font_px, 700) {
                    layout = l2;
                    word_w = w2;
                }
            }
        }

        // Map progress across the full pixel span including leading/trailing feather margins
        // so p = 0.0 kisses the leftmost stroke and p = 1.0 completes the rightmost stroke seamlessly!
        let sweep_pad = feather_px * 0.50;
        let p_min = -(sweep_pad / word_w.max(8.0)) - 0.12;
        let p_max = 1.0 + (sweep_pad / word_w.max(8.0)) + 0.35;

        if raw_prog <= p_min || raw_prog >= p_max {
            let a = (if raw_prog >= p_max { 1.0 } else { pending_a }) * line_alpha;
            let mut c = pal.text_primary;
            c.a = a;
            gpu.set_brush(c);
            unsafe {
                gpu.dc.DrawTextLayout(
                    Vector2 { X: cx, Y: cy },
                    &layout,
                    &gpu.brush,
                    D2D1_DRAW_TEXT_OPTIONS_NO_SNAP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                );
            }
            cx += word_w;
            continue;
        }

        // Continuous subpixel frontier X across [cx - sweep_pad .. cx + word_w + sweep_pad]
        let p_sweep = raw_prog.clamp(-0.25, 1.35);
        let frontier_x = lerp(cx - sweep_pad, cx + word_w + sweep_pad, p_sweep.clamp(0.0, 1.0));
        let grad_start_x = frontier_x - feather_px * 0.55;
        let grad_end_x = frontier_x + feather_px * 0.45;

        // Smooth asymmetric word lift: glides gently up (-2.4px) as light enters, settles gracefully after 1.0
        let lift_env = if raw_prog < 0.0 {
            0.0
        } else if raw_prog < 0.35 {
            let t = raw_prog / 0.35;
            t * t * (3.0 - 2.0 * t)
        } else if raw_prog < 0.85 {
            1.0
        } else if raw_prog < 1.35 {
            let t = 1.0 - (raw_prog - 0.85) / 0.50;
            t * t * (3.0 - 2.0 * t)
        } else {
            0.0
        };
        // Short syllables need less vertical travel than sustained notes.
        let duration_weight = smoothstep01((raw_dur - 115.0) / 580.0);
        let lift = lift_env * (0.8 + 1.6 * duration_weight) * (font_px / 36.0).clamp(0.75, 1.2);

        // Average CJK stroke-density attenuation for subtle moving frontier luminance (zero overexposure on dense kanji)
        let mut att_sum = 0.0f32;
        let mut att_cnt = 0u32;
        for ch in w.text.chars() {
            if !ch.is_whitespace() {
                att_sum += cjk_stroke_attenuation(ch);
                att_cnt += 1;
            }
        }
        let avg_att = if att_cnt > 0 { att_sum / att_cnt as f32 } else { 1.0 };
        let crest = if raw_prog > -0.05 && raw_prog < 1.10 {
            let u = ((raw_prog + 0.05) / 1.15).clamp(0.0, 1.0);
            (u * std::f32::consts::PI).sin()
        } else {
            0.0
        };
        let glow_alpha = crest * avg_att * 0.20 * line_alpha;

        gpu.draw_karaoke_word_sweep(
            &layout,
            cx,
            cy - lift,
            grad_start_x,
            grad_end_x,
            pal.is_light,
            line_alpha,
            frontier_x,
            feather_px * 0.72,
            glow_alpha,
        );

        cx += word_w;
    }
}

pub(super) fn render_artwork_flight(gpu: &mut GpuEngine, state: &AppState, pal: Palette) {
    let (Some(f), Some((cur, r))) = (&state.artwork_flight, state.flight_rect(Instant::now())) else {
        return;
    };
    let s = (cur.w / 320.0).clamp(0.3, 1.25);
    gpu.draw_directional_shadow(cur, r, s, pal.is_light, Some(pal.accent_solid_rgb), 1.0);
    gpu.draw_squircle_artwork(cur, r, &f.artwork_url, pal.card_hover, 1.0);
}
