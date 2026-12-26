use super::*;

pub(super) fn render_track_context_menu(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    w: f32,
    h: f32,
    frame: &mut UiFrame,
) {
    let Some(menu) = state.track_menu.clone() else {
        return;
    };
    let t = state.menu_progress(menu.opened_at, 0.18);
    let mx = state.mouse_x;
    let my = state.mouse_y;

    // Full-screen invisible scrim: clicking outside closes the menu cleanly
    frame.push_hit(RectF::new(0.0, 0.0, w, h), UiAction::CloseTrackMenu, false);

    let tr = &menu.track;
    let is_loved = state.is_track_loved(tr);
    let has_artist = !tr.artist.trim().is_empty();
    let playlists = state.playlists.clone();
    let shown_pls = playlists.len().min(12);
    let pl_extra_h = if menu.show_playlists {
        (shown_pls as f32) * 30.0 + 36.0
    } else {
        0.0
    };

    // 1: Love, 2: Add to Playlist, 3: Add to Library, 4: Play Next,
    // 5: Play Later, 6: Start Track Radio, 7: Go to Artist (optional), 8: Copy
    let removal = match &menu.origin {
        TrackOrigin::None => None,
        TrackOrigin::Queue(index) => Some((
            "從待播清單移除",
            UiAction::EditQueue(QueueEdit::Remove {
                index: *index,
                id: tr.effective_id().to_string(),
            }),
        )),
        TrackOrigin::Playlist(card) => Some((
            "從這個播放列表移除",
            UiAction::RemoveFromPlaylist(card.clone(), tr.clone()),
        )),
    };
    let item_count = 7 + has_artist as usize + removal.is_some() as usize;
    let menu_w = 248.0f32;
    let header_h = 48.0f32;
    let row_h = 34.0f32;
    let menu_h = header_h + (item_count as f32) * row_h + pl_extra_h + 16.0;

    let px = (menu.x - menu_w * 0.85).clamp(14.0, (w - menu_w - 14.0).max(14.0));
    let mut py = menu.y;
    if py + menu_h > h - 14.0 {
        py = (menu.y - menu_h - 8.0).clamp(48.0, (h - menu_h - 14.0).max(48.0));
    }
    py = py.clamp(48.0, (h - menu_h - 14.0).max(48.0));
    let mr = RectF::new(px, py + (1.0 - t) * -6.0, menu_w, menu_h);

    gpu.draw_directional_shadow(mr, 16.0, 0.90, pal.is_light, None, t);
    gpu.draw_liquid_glass(GlassParams {
        rect: mr,
        radius: 16.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.44 } else { 0.38 },
        refraction_px: 13.0,
        dispersion_px: 1.6,
        accent_rgb: pal.accent_solid_rgb,
        accent_mix: 0.22,
        extra_glow: 0.18,
    });
    gpu.fill_squircle(
        mr,
        16.0,
        color_rgba(
            if pal.is_light { 0xffffff } else { 0x10121b },
            if pal.is_light { 0.22 * t } else { 0.16 * t },
        ),
    );
    gpu.stroke_squircle(
        mr,
        16.0,
        color_rgba(
            if pal.is_light { 0xffffff } else { 0xffffff },
            if pal.is_light { 0.72 * t } else { 0.22 * t },
        ),
        1.0,
    );
    frame.push_hit(mr, UiAction::Occlude, false);

    // Mini track header
    let art_u = if !tr.artwork_small.is_empty() {
        tr.artwork_small.as_str()
    } else {
        tr.artwork.as_str()
    };
    if !art_u.is_empty() {
        state.ensure_art_loaded(art_u);
    }
    let art_r = RectF::new(mr.x + 12.0, mr.y + 10.0, 28.0, 28.0);
    gpu.draw_squircle_artwork(art_r, 6.0, art_u, pal.card_bg, t);
    let mut tp = pal.text_primary;
    tp.a *= t;
    let mut ts = pal.text_secondary;
    ts.a *= t;
    let mut tm = pal.text_muted;
    tm.a *= t;
    gpu.draw_text(
        &tr.title,
        RectF::new(art_r.right() + 9.0, mr.y + 8.0, menu_w - 60.0, 17.0),
        12.0,
        600,
        tp,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        &tr.artist,
        RectF::new(art_r.right() + 9.0, mr.y + 24.0, menu_w - 60.0, 15.0),
        10.5,
        400,
        tm,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );

    // Divider
    gpu.fill_squircle(
        RectF::new(mr.x + 12.0, mr.y + header_h - 1.0, menu_w - 24.0, 1.0),
        0.5,
        pal.border_subtle,
    );

    let mut cy = mr.y + header_h + 6.0;
    let draw_item = |gpu: &mut GpuEngine,
                     frame: &mut UiFrame,
                     cy: &mut f32,
                     icon: Icon,
                     icon_col: D2D1_COLOR_F,
                     label: &str,
                     trailing: Option<&str>,
                     action: UiAction| {
        let ir = RectF::new(mr.x + 7.0, *cy, menu_w - 14.0, row_h);
        let hov = ir.contains(mx, my);
        if hov {
            gpu.fill_squircle(ir, 8.0, pal.hover_wash);
        }
        gpu.set_brush(icon_col);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            icon,
            ir.x + 16.0,
            ir.y + row_h * 0.5,
            14.0,
            &gpu.brush.clone().into(),
        );
        gpu.draw_text(
            label,
            RectF::new(ir.x + 34.0, ir.y, ir.w - 58.0, row_h),
            12.5,
            500,
            tp,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        if let Some(tr_lbl) = trailing {
            gpu.draw_text(
                tr_lbl,
                RectF::new(ir.right() - 24.0, ir.y, 16.0, row_h),
                11.0,
                600,
                tm,
                false,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                false,
            );
        }
        frame.push_hit(ir, action, true);
        *cy += row_h;
    };

    // 1. Love / Unlove
    draw_item(
        gpu,
        frame,
        &mut cy,
        if is_loved { Icon::HeartFilled } else { Icon::Heart },
        if is_loved { color_rgba(HEART_PINK, t) } else { pal.accent_ink },
        if is_loved { "取消喜愛這首歌" } else { "喜愛這首歌" },
        None,
        UiAction::ToggleLoveTrack(tr.clone()),
    );

    // 2. Add to Playlist (expandable inline list for both Apple Music & Spotify)
    draw_item(
        gpu,
        frame,
        &mut cy,
        Icon::Plus,
        pal.accent_ink,
        "加入播放列表",
        Some(if menu.show_playlists { "▾" } else { "▸" }),
        UiAction::ToggleMenuPlaylists,
    );

    if menu.show_playlists {
        let box_h = (shown_pls as f32) * 30.0 + 30.0;
        let sub_r = RectF::new(mr.x + 10.0, cy, menu_w - 20.0, box_h);
        gpu.fill_squircle(
            sub_r,
            10.0,
            color_rgba(
                if pal.is_light { 0x0f172a } else { 0xffffff },
                if pal.is_light { 0.06 * t } else { 0.08 * t },
            ),
        );
        gpu.stroke_squircle(sub_r, 10.0, pal.border_subtle, 0.8);
        let mut sy = cy + 2.0;
        for pl in playlists.iter().take(12) {
            let pr = RectF::new(sub_r.x + 4.0, sy, sub_r.w - 8.0, 28.0);
            if pr.contains(mx, my) {
                gpu.fill_squircle(pr, 6.0, pal.hover_wash);
            }
            gpu.draw_text(
                &pl.name,
                RectF::new(pr.x + 10.0, pr.y, pr.w - 16.0, 28.0),
                12.0,
                500,
                tp,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            frame.push_hit(
                pr,
                UiAction::AddTrackToPlaylist {
                    playlist_id: pl.id.clone(),
                    playlist_name: pl.name.clone(),
                    track: tr.clone(),
                },
                true,
            );
            sy += 30.0;
        }
        let new_r = RectF::new(sub_r.x + 4.0, sy, sub_r.w - 8.0, 26.0);
        if new_r.contains(mx, my) {
            gpu.fill_squircle(new_r, 6.0, pal.accent_soft);
        }
        gpu.draw_text(
            "＋ 建立新播放列表…",
            RectF::new(new_r.x + 10.0, new_r.y, new_r.w - 16.0, 26.0),
            12.0,
            600,
            pal.accent_ink,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        frame.push_hit(
            new_r,
            UiAction::OpenPlaylistModal(PlaylistModalKind::Create {
                pending_track: Some(tr.clone()),
            }),
            true,
        );
        cy += box_h + 6.0;
    }

    // 3. Add to Library
    draw_item(
        gpu,
        frame,
        &mut cy,
        Icon::Songs,
        ts,
        "加入資料庫",
        None,
        UiAction::AddToLibrary {
            col_type: "songs".to_string(),
            id: tr.id.clone(),
            catalog_id: tr.catalog_id.clone(),
            label: tr.title.clone(),
        },
    );

    // 4. Play Next
    draw_item(
        gpu,
        frame,
        &mut cy,
        Icon::Play,
        ts,
        "下一首播放",
        None,
        UiAction::QueueTrack {
            track: tr.clone(),
            play_next: true,
        },
    );

    // 5. Play Later
    draw_item(
        gpu,
        frame,
        &mut cy,
        Icon::Queue,
        ts,
        "稍後播放",
        None,
        UiAction::QueueTrack {
            track: tr.clone(),
            play_next: false,
        },
    );

    // 6. Start Track Radio (similar songs station)
    draw_item(
        gpu,
        frame,
        &mut cy,
        Icon::Radio,
        pal.accent_ink,
        "開啟相似歌曲電台",
        None,
        UiAction::StartTrackRadio(tr.clone()),
    );

    // 7. Go to Artist
    if has_artist {
        draw_item(
            gpu,
            frame,
            &mut cy,
            Icon::Search,
            ts,
            "前往藝人頁面",
            None,
            UiAction::OpenArtist {
                name: tr.artist.clone(),
                id: None,
            },
        );
    }

    // 7. Copy Title & Artist
    let copy_str = if has_artist {
        format!("{} - {}", tr.title, tr.artist)
    } else {
        tr.title.clone()
    };
    draw_item(
        gpu,
        frame,
        &mut cy,
        Icon::Lyrics,
        ts,
        "複製歌名與藝人",
        None,
        UiAction::CopyText(copy_str),
    );

    if let Some((label, action)) = removal {
        draw_item(
            gpu,
            frame,
            &mut cy,
            Icon::WinClose,
            color_rgba(RED_ERR, t),
            label,
            None,
            action,
        );
    }
}

/// Menu of a playlist: rename and delete.
pub(super) fn render_playlist_menu(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    w: f32,
    h: f32,
    frame: &mut UiFrame,
) {
    let Some(ref menu) = state.playlist_menu else {
        return;
    };
    let t = state.menu_progress(menu.opened_at, 0.18);
    let (mx, my) = (state.mouse_x, state.mouse_y);
    frame.push_hit(RectF::new(0.0, 0.0, w, h), UiAction::ClosePlaylistMenu, false);

    let card = &menu.card;
    let mut items: Vec<(Icon, D2D1_COLOR_F, &str, UiAction)> = vec![(
        Icon::Play,
        pal.text_secondary,
        "立即播放",
        UiAction::PlayCollection(card.col_type.clone(), card.id.clone()),
    )];
    if card.can_edit {
        items.push((
            Icon::Lyrics,
            pal.text_secondary,
            "重新命名…",
            UiAction::OpenPlaylistModal(PlaylistModalKind::Rename(card.clone())),
        ));
    }
    items.push((
        Icon::WinClose,
        color_rgba(RED_ERR, 1.0),
        if card.can_edit { "刪除播放列表…" } else { "從資料庫移除…" },
        UiAction::OpenPlaylistModal(PlaylistModalKind::Delete(card.clone())),
    ));

    const MENU_W: f32 = 212.0;
    const ROW_H: f32 = 34.0;
    let menu_h = items.len() as f32 * ROW_H + 14.0;
    let px = (menu.x - MENU_W * 0.85).clamp(14.0, (w - MENU_W - 14.0).max(14.0));
    let mut py = menu.y;
    if py + menu_h > h - 14.0 {
        py = menu.y - menu_h - 8.0;
    }
    py = py.clamp(48.0, (h - menu_h - 14.0).max(48.0));
    let mr = RectF::new(px, py + (1.0 - t) * -6.0, MENU_W, menu_h);
    gpu.draw_directional_shadow(mr, 14.0, 0.90, pal.is_light, None, t);
    gpu.draw_liquid_glass(GlassParams {
        rect: mr,
        radius: 14.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.44 } else { 0.38 },
        refraction_px: 13.0,
        dispersion_px: 1.6,
        accent_rgb: pal.accent_solid_rgb,
        accent_mix: 0.22,
        extra_glow: 0.18,
    });
    gpu.fill_squircle(
        mr,
        14.0,
        color_rgba(
            if pal.is_light { 0xffffff } else { 0x10121b },
            if pal.is_light { 0.22 * t } else { 0.16 * t },
        ),
    );
    gpu.stroke_squircle(
        mr,
        14.0,
        color_rgba(0xffffff, if pal.is_light { 0.72 * t } else { 0.22 * t }),
        1.0,
    );
    frame.push_hit(mr, UiAction::Occlude, false);

    let mut y = mr.y + 7.0;
    for (icon, mut col, label, action) in items {
        let row = RectF::new(mr.x + 7.0, y, MENU_W - 14.0, ROW_H);
        if row.contains(mx, my) {
            gpu.fill_squircle(row, 8.0, pal.hover_wash);
        }
        col.a *= t;
        gpu.set_brush(col);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            icon,
            row.x + 16.0,
            row.y + ROW_H * 0.5,
            if icon == Icon::WinClose { 11.0 } else { 14.0 },
            &gpu.brush.clone().into(),
        );
        let mut tc = pal.text_primary;
        tc.a *= t;
        gpu.draw_text(
            label,
            RectF::new(row.x + 34.0, row.y, row.w - 42.0, ROW_H),
            12.5,
            500,
            tc,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        frame.push_hit(row, action, true);
        y += ROW_H;
    }
}

pub(super) fn render_playlist_modal(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    w: f32,
    h: f32,
    frame: &mut UiFrame,
) {
    let Some(ref modal) = state.playlist_modal else {
        return;
    };
    let t = state.menu_progress(modal.opened_at, 0.22);
    // Dimmed backdrop
    let full = RectF::new(0.0, 0.0, w, h);
    gpu.fill_squircle(full, 0.0, color_rgba(0x05060c, 0.48 * t));
    frame.push_hit(full, UiAction::ClosePlaylistModal, false);

    let (title, note, ok_label) = match &modal.kind {
        PlaylistModalKind::Create { pending_track } => (
            "建立新播放列表".to_string(),
            pending_track
                .as_ref()
                .map(|tr| format!("建立後自動加入「{}」", tr.title))
                .unwrap_or_default(),
            "建立",
        ),
        PlaylistModalKind::Rename(_) => ("重新命名播放列表".to_string(), String::new(), "儲存"),
        PlaylistModalKind::Delete(card) if card.can_edit => (
            format!("刪除「{}」？", card.name),
            match state.active_platform {
                ActivePlatform::AppleMusic => {
                    "這個播放列表會從你的 Apple Music 帳戶刪除，而且無法復原。裡面的歌曲不受影響。"
                }
                ActivePlatform::Spotify => {
                    "這個播放列表會從你的 Spotify 帳戶刪除。裡面的歌曲不受影響。"
                }
            }
            .to_string(),
            "刪除",
        ),
        PlaylistModalKind::Delete(card) => (
            format!("移除「{}」？", card.name),
            "這個播放列表會從你的資料庫移除，之後仍可以再次加入。".to_string(),
            "移除",
        ),
    };
    let is_delete = matches!(modal.kind, PlaylistModalKind::Delete(_));

    let mw = 390.0f32;
    let mh = if is_delete {
        168.0
    } else if note.is_empty() {
        174.0
    } else {
        196.0
    };
    let mr = RectF::new(
        (w - mw) * 0.5,
        (h - mh) * 0.5 + (1.0 - t) * 12.0,
        mw,
        mh,
    );
    gpu.draw_directional_shadow(mr, 18.0, 1.0, pal.is_light, None, t);
    gpu.draw_liquid_glass(GlassParams {
        rect: mr,
        radius: 18.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.48 } else { 0.44 },
        refraction_px: 14.0,
        dispersion_px: 1.6,
        accent_rgb: pal.accent_solid_rgb,
        accent_mix: 0.22,
        extra_glow: 0.16,
    });
    gpu.fill_squircle(
        mr,
        18.0,
        color_rgba(
            if pal.is_light { 0xffffff } else { 0x10121c },
            if pal.is_light { 0.28 * t } else { 0.20 * t },
        ),
    );
    gpu.stroke_squircle(
        mr,
        18.0,
        color_rgba(0xffffff, if pal.is_light { 0.78 * t } else { 0.22 * t }),
        1.0,
    );
    frame.push_hit(mr, UiAction::Occlude, false);

    gpu.draw_text(
        &title,
        RectF::new(mr.x + 22.0, mr.y + 18.0, mw - 44.0, 26.0),
        17.0,
        700,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let mut iy = mr.y + 52.0;
    if !note.is_empty() {
        gpu.draw_text(
            &note,
            RectF::new(mr.x + 22.0, mr.y + 46.0, mw - 44.0, if is_delete { 48.0 } else { 20.0 }),
            if is_delete { 13.0 } else { 12.0 },
            400,
            pal.text_secondary,
            is_delete,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        iy = mr.y + 74.0;
    }

    if !is_delete {
        render_playlist_name_input(gpu, state, pal, RectF::new(mr.x + 22.0, iy, mw - 44.0, 38.0), frame);
    }

    let by = mr.bottom() - 52.0;
    let ok_r = RectF::new(mr.right() - 102.0, by, 80.0, 34.0);
    let cancel_r = RectF::new(ok_r.x - 86.0, by, 76.0, 34.0);
    gpu.fill_squircle(cancel_r, 10.0, pal.card_bg);
    gpu.stroke_squircle(cancel_r, 10.0, pal.border_subtle, 1.0);
    gpu.draw_text(
        "取消",
        cancel_r,
        13.0,
        600,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(cancel_r, UiAction::ClosePlaylistModal, true);

    gpu.fill_squircle(
        ok_r,
        10.0,
        if is_delete { color_rgba(0xdc2626, 1.0) } else { pal.accent_solid },
    );
    gpu.draw_text(
        ok_label,
        ok_r,
        13.0,
        600,
        color_rgba(0xffffff, 1.0),
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(ok_r, UiAction::SubmitPlaylistModal, true);
}

fn render_playlist_name_input(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    in_r: RectF,
    frame: &mut UiFrame,
) {
    let foc = state.focused_input == InputField::NewPlaylistName;
    gpu.fill_squircle(in_r, 10.0, pal.input_bg);
    gpu.stroke_squircle(
        in_r,
        10.0,
        if foc { pal.accent_ink } else { pal.border_subtle },
        if foc { 1.4 } else { 1.0 },
    );
    let text_r = in_r.inset(12.0, 0.0);
    let val = &state.new_playlist_input;
    let sel_id = fnv1a64("input:new_playlist", 1, 0);
    if foc && state.input_all_selected && !val.is_empty() {
        let mut hl = pal.accent_solid;
        hl.a = if pal.is_light { 0.30 } else { 0.44 };
        gpu.draw_text_selection_highlight(
            val,
            text_r,
            13.0,
            400,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            0,
            val.encode_utf16().count(),
            hl,
        );
    }
    let disp = if val.is_empty() {
        if foc { "" } else { "輸入播放列表名稱…" }
    } else {
        val.as_str()
    };
    gpu.draw_text(
        disp,
        text_r,
        13.0,
        400,
        if val.is_empty() { pal.text_muted } else { pal.text_primary },
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    if foc && !state.input_all_selected {
        gpu.draw_text_caret(
            val,
            text_r,
            13.0,
            400,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            val.encode_utf16().count(),
            pal.accent_ink,
        );
    }
    frame.push_hit(in_r, UiAction::FocusInput(InputField::NewPlaylistName), true);
    frame.push_selectable(
        sel_id,
        text_r,
        val,
        13.0,
        400,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        true,
    );
}

pub(super) fn render_spotify_device_menu(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    w: f32,
    h: f32,
    frame: &mut UiFrame,
) {
    let mx = state.mouse_x;
    let my = state.mouse_y;
    frame.push_hit(
        RectF::new(0.0, 0.0, w, h),
        UiAction::CloseSpotifyDeviceMenu,
        false,
    );

    let devs = &state.spotify_devices;
    let menu_w = 304.0f32;
    let header_h = 44.0f32;
    let row_h = 42.0f32;
    let body_h = if devs.is_empty() {
        62.0
    } else {
        (devs.len().min(10) as f32) * row_h + 8.0
    };
    let footer_h = 54.0f32;
    let menu_h = header_h + body_h + footer_h + 6.0;

    let (px, py) = if state.is_moon() && state.immersive_open {
        ((w - menu_w - 24.0).max(16.0), (h - menu_h - 92.0).max(54.0))
    } else if state.cinema_mode {
        (56.0f32, (h - menu_h - 86.0).clamp(54.0, (h - menu_h - 16.0).max(54.0)))
    } else {
        ((w - menu_w - 116.0).clamp(16.0, (w - menu_w - 16.0).max(16.0)), 48.0)
    };
    let mr = RectF::new(px, py + menu_rise(state), menu_w, menu_h);

    gpu.draw_directional_shadow(mr, 16.0, 0.90, pal.is_light, None, 1.0);
    gpu.draw_liquid_glass(GlassParams {
        rect: mr,
        radius: 16.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.46 } else { 0.42 },
        refraction_px: 13.0,
        dispersion_px: 1.5,
        accent_rgb: [0.11, 0.72, 0.33],
        accent_mix: 0.22,
        extra_glow: 0.16,
    });
    gpu.fill_squircle(
        mr,
        16.0,
        color_rgba(
            if pal.is_light { 0xffffff } else { 0x0e1417 },
            if pal.is_light { 0.24 } else { 0.18 },
        ),
    );
    gpu.stroke_squircle(mr, 16.0, color_rgba(SPOTIFY_GREEN, 0.45), 1.0);
    frame.push_hit(mr, UiAction::Occlude, false);

    // Header + Refresh button
    gpu.draw_text(
        "Spotify Connect 裝置",
        RectF::new(mr.x + 14.0, mr.y + 10.0, menu_w - 94.0, 24.0),
        13.0,
        700,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let ref_r = RectF::new(mr.right() - 74.0, mr.y + 9.0, 60.0, 26.0);
    let ref_hov = ref_r.contains(mx, my);
    gpu.fill_squircle(ref_r, 8.0, if ref_hov { pal.hover_wash } else { pal.input_bg });
    gpu.stroke_squircle(ref_r, 8.0, pal.border_subtle, 0.9);
    gpu.draw_text(
        "重新整理",
        ref_r,
        11.0,
        600,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(ref_r, UiAction::RefreshSpotifyDevices, true);

    gpu.fill_squircle(
        RectF::new(mr.x + 12.0, mr.y + header_h - 1.0, menu_w - 24.0, 1.0),
        0.5,
        pal.border_subtle,
    );

    if devs.is_empty() {
        gpu.draw_text(
            "找不到可用的 Spotify 裝置\n按下方按鈕，即可在這台電腦播放",
            RectF::new(mr.x + 16.0, mr.y + header_h + 10.0, menu_w - 32.0, 44.0),
            12.0,
            400,
            pal.text_muted,
            true,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
    } else {
        let mut cy = mr.y + header_h + 6.0;
        for d in devs.iter().take(10) {
            let rr = RectF::new(mr.x + 8.0, cy, menu_w - 16.0, row_h - 4.0);
            let hov = rr.contains(mx, my);
            if d.is_active {
                gpu.fill_squircle(
                    rr,
                    10.0,
                    color_rgba(SPOTIFY_GREEN, if pal.is_light { 0.14 } else { 0.22 }),
                );
            } else if hov {
                gpu.fill_squircle(rr, 10.0, pal.hover_wash);
            }
            gpu.fill_squircle(
                RectF::new(rr.x + 12.0, rr.y + (rr.h - 8.0) * 0.5, 8.0, 8.0),
                4.0,
                if d.is_active { color_rgba(SPOTIFY_GREEN, 1.0) } else { pal.text_muted },
            );
            gpu.draw_text(
                &d.name,
                RectF::new(rr.x + 28.0, rr.y + 4.0, rr.w - 84.0, 17.0),
                12.5,
                if d.is_active { 700 } else { 500 },
                if d.is_active {
                    color_rgba(if pal.is_light { 0x0d5c2b } else { 0x86efac }, 1.0)
                } else {
                    pal.text_primary
                },
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            gpu.draw_text(
                &d.device_type,
                RectF::new(rr.x + 28.0, rr.y + 20.0, rr.w - 84.0, 14.0),
                10.5,
                400,
                pal.text_muted,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            if d.is_active {
                gpu.draw_text(
                    "使用中",
                    RectF::new(rr.right() - 56.0, rr.y, 46.0, rr.h),
                    11.0,
                    600,
                    color_rgba(SPOTIFY_GREEN, 1.0),
                    false,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                    false,
                );
            }
            frame.push_hit(
                rr,
                UiAction::TransferSpotifyDevice(d.id.clone(), d.name.clone()),
                true,
            );
            cy += row_h;
        }
    }

    // Footer bar: Official Spotify Soloist lossless audio engine status
    let fy = mr.bottom() - footer_h - 4.0;
    gpu.fill_squircle(
        RectF::new(mr.x + 12.0, fy, menu_w - 24.0, 1.0),
        0.5,
        pal.border_subtle,
    );
    let f_inner = RectF::new(mr.x + 10.0, fy + 9.0, menu_w - 20.0, 38.0);
    match &state.soloist_status {
        SoloistStatus::Ready => {
            gpu.fill_squircle(
                RectF::new(f_inner.x + 8.0, f_inner.y + 15.0, 7.0, 7.0),
                3.5,
                color_rgba(SPOTIFY_GREEN, 1.0),
            );
            let sq = spotify_soloist::quality_short_label(&state.settings.spotify_audio_quality);
            let sq_detail = if state.settings.spotify_audio_quality == "lossless" {
                "已啟動 · 無損 24-bit".to_string()
            } else {
                format!("已啟動 · {sq}")
            };
            gpu.draw_text(
                &sq_detail,
                RectF::new(f_inner.x + 22.0, f_inner.y, f_inner.w - 80.0, f_inner.h),
                11.5,
                600,
                color_rgba(if pal.is_light { 0x0d5c2b } else { 0x86efac }, 1.0),
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            let stop_r = RectF::new(f_inner.right() - 52.0, f_inner.y + 6.0, 48.0, 26.0);
            let stop_hov = stop_r.contains(mx, my);
            gpu.fill_squircle(stop_r, 8.0, if stop_hov { pal.hover_wash } else { pal.input_bg });
            gpu.stroke_squircle(stop_r, 8.0, pal.border_subtle, 0.9);
            gpu.draw_text(
                "停止",
                stop_r,
                11.0,
                600,
                pal.text_secondary,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(stop_r, UiAction::StopSoloist, true);
        }
        SoloistStatus::Reconnecting(_)
        | SoloistStatus::WaitingPair
        | SoloistStatus::Downloading
        | SoloistStatus::Starting => {
            gpu.fill_squircle(
                RectF::new(f_inner.x + 8.0, f_inner.y + 15.0, 7.0, 7.0),
                3.5,
                color_rgba(0xf59e0b, 1.0),
            );
            let txt = match state.soloist_status {
                SoloistStatus::Reconnecting(_) => "正在重新連線至 Soloist…",
                SoloistStatus::WaitingPair => "請在 Spotify App 選「Nyx Soloist」",
                SoloistStatus::Downloading => "正在下載 Soloist…",
                _ => "正在啟動 Soloist…",
            };
            gpu.draw_text(
                txt,
                RectF::new(f_inner.x + 22.0, f_inner.y, f_inner.w - 80.0, f_inner.h),
                11.0,
                600,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            let cancel_r = RectF::new(f_inner.right() - 52.0, f_inner.y + 6.0, 48.0, 26.0);
            gpu.fill_squircle(cancel_r, 8.0, pal.input_bg);
            gpu.stroke_squircle(cancel_r, 8.0, pal.border_subtle, 0.9);
            gpu.draw_text(
                "停止",
                cancel_r,
                11.0,
                600,
                pal.text_secondary,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(cancel_r, UiAction::StopSoloist, true);
        }
        SoloistStatus::Stopped | SoloistStatus::Error(_) if spotify_soloist::has_api_key() => {
            let hov = f_inner.contains(mx, my);
            gpu.fill_squircle(
                f_inner,
                10.0,
                color_rgba(
                    SPOTIFY_GREEN,
                    if hov {
                        if pal.is_light { 0.24 } else { 0.30 }
                    } else if pal.is_light {
                        0.14
                    } else {
                        0.18
                    },
                ),
            );
            gpu.stroke_squircle(
                f_inner,
                10.0,
                color_rgba(SPOTIFY_GREEN, if hov { 0.72 } else { 0.45 }),
                1.0,
            );
            gpu.draw_text(
                "＋ 在這台電腦播放（Nyx Soloist）",
                f_inner,
                11.5,
                700,
                color_rgba(if pal.is_light { 0x0d5c2b } else { 0x86efac }, 1.0),
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(f_inner, UiAction::StartSoloist, true);
        }
        _ => {
            let hov = f_inner.contains(mx, my);
            gpu.fill_squircle(
                f_inner,
                10.0,
                color_rgba(
                    SPOTIFY_GREEN,
                    if hov {
                        if pal.is_light { 0.24 } else { 0.30 }
                    } else if pal.is_light {
                        0.14
                    } else {
                        0.18
                    },
                ),
            );
            gpu.stroke_squircle(
                f_inner,
                10.0,
                color_rgba(SPOTIFY_GREEN, if hov { 0.72 } else { 0.45 }),
                1.0,
            );
            gpu.draw_text(
                "到設定貼上 API Key，啟用無損播放",
                f_inner,
                11.3,
                700,
                color_rgba(if pal.is_light { 0x0d5c2b } else { 0x86efac }, 1.0),
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(f_inner, UiAction::Nav(ActiveView::Settings), true);
        }
    }
}

/// Glass panel behind a floating menu; clicks on it do not reach what is below.
/// Offset of a menu that is still opening, for menus without a time of their own.
fn menu_rise(state: &AppState) -> f32 {
    state.menu_shown_at.map_or(0.0, |at| (1.0 - state.menu_progress(at, 0.24)) * -8.0)
}

fn draw_menu_panel(gpu: &mut GpuEngine, pal: Palette, mr: RectF, frame: &mut UiFrame) {
    gpu.draw_directional_shadow(mr, 16.0, 0.90, pal.is_light, None, 1.0);
    gpu.draw_liquid_glass(GlassParams {
        rect: mr,
        radius: 16.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.44 } else { 0.38 },
        refraction_px: 13.0,
        dispersion_px: 1.6,
        accent_rgb: pal.accent_solid_rgb,
        accent_mix: 0.22,
        extra_glow: 0.18,
    });
    gpu.fill_squircle(
        mr,
        16.0,
        color_rgba(
            if pal.is_light { 0xffffff } else { 0x10121b },
            if pal.is_light { 0.22 } else { 0.18 },
        ),
    );
    gpu.stroke_squircle(
        mr,
        16.0,
        color_rgba(0xffffff, if pal.is_light { 0.72 } else { 0.22 }),
        1.0,
    );
    frame.push_hit(mr, UiAction::Occlude, false);
}

pub(super) fn render_sleep_menu(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    w: f32,
    h: f32,
    frame: &mut UiFrame,
) {
    let Some((right, top)) = state.sleep_menu else {
        return;
    };
    frame.push_hit(RectF::new(0.0, 0.0, w, h), UiAction::CloseSleepMenu, false);

    let mut rows: Vec<(String, bool, UiAction)> = SLEEP_MINUTES
        .iter()
        .map(|&m| (format!("{m} 分鐘後"), false, UiAction::SetSleepMinutes(m)))
        .collect();
    if state.snap.now_playing.is_some() {
        let on = matches!(state.sleep_timer, Some(SleepTimer::EndOfTrack { .. }));
        rows.push(("播完這首歌".to_string(), on, UiAction::SetSleepEndOfTrack));
    }
    if state.sleep_timer.is_some() {
        rows.push(("關閉定時器".to_string(), false, UiAction::CancelSleepTimer));
    }

    const ROW_H: f32 = 33.0;
    const HEADER_H: f32 = 36.0;
    let menu_w = 188.0f32;
    let mr = RectF::new(
        (right - menu_w).max(16.0),
        top + menu_rise(state),
        menu_w,
        HEADER_H + rows.len() as f32 * ROW_H + 12.0,
    );
    draw_menu_panel(gpu, pal, mr, frame);
    let heading = match state.sleep_timer {
        Some(SleepTimer::At(at)) => {
            let left = at.saturating_duration_since(Instant::now()).as_secs();
            format!("{} 分鐘後暫停播放", left.div_ceil(60).max(1))
        }
        _ => "多久後暫停播放".to_string(),
    };
    gpu.draw_text(
        &heading,
        RectF::new(mr.x + 14.0, mr.y + 8.0, menu_w - 28.0, 22.0),
        12.0,
        700,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.fill_squircle(
        RectF::new(mr.x + 12.0, mr.y + HEADER_H - 1.0, menu_w - 24.0, 1.0),
        0.5,
        pal.border_subtle,
    );
    let mut y = mr.y + HEADER_H + 5.0;
    for (label, on, action) in rows {
        let rr = RectF::new(mr.x + 7.0, y, menu_w - 14.0, ROW_H);
        if on {
            gpu.fill_squircle(rr, 9.0, pal.accent_soft);
        } else if rr.contains(state.mouse_x, state.mouse_y) {
            gpu.fill_squircle(rr, 9.0, pal.hover_wash);
        }
        gpu.draw_text(
            &label,
            RectF::new(rr.x + 10.0, rr.y, rr.w - 20.0, rr.h),
            12.5,
            if on { 700 } else { 500 },
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        frame.push_hit(rr, action, true);
        y += ROW_H;
    }
}

/// How the lyrics of the current song are shifted, in words.
fn lyrics_offset_label(offset_ms: i64) -> String {
    let sec = offset_ms.abs() as f64 / 1000.0;
    match offset_ms {
        0 => "未調整".to_string(),
        1.. => format!("提早 {sec:.1} 秒"),
        _ => format!("延後 {sec:.1} 秒"),
    }
}

/// Timing section at the bottom of the lyrics menu.
fn render_lyrics_offset_rows(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    r: RectF,
    frame: &mut UiFrame,
) {
    let (mx, my) = (state.mouse_x, state.mouse_y);
    let offset = state.lyrics_offset_ms();
    gpu.fill_squircle(RectF::new(r.x, r.y, r.w, 1.0), 0.5, pal.border_subtle);
    gpu.draw_text(
        "這首歌的歌詞時間",
        RectF::new(r.x + 2.0, r.y + 8.0, 120.0, 20.0),
        12.0,
        700,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        &lyrics_offset_label(offset),
        RectF::new(r.x + 100.0, r.y + 8.0, r.w - 102.0, 20.0),
        12.0,
        600,
        if offset == 0 { pal.text_muted } else { pal.accent_ink },
        false,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        true,
    );

    // 重設 keeps its place even when there is nothing to reset, so that the other buttons
    // do not move under the pointer.
    let buttons = [
        ("慢 0.5", Some(-500)),
        ("慢 0.1", Some(-100)),
        ("快 0.1", Some(100)),
        ("快 0.5", Some(500)),
        ("重設", None),
    ];
    let gap = 5.0f32;
    let bw = (r.w - gap * (buttons.len() - 1) as f32) / buttons.len() as f32;
    for (i, (label, delta)) in buttons.into_iter().enumerate() {
        let b = RectF::new(r.x + i as f32 * (bw + gap), r.y + 33.0, bw, 28.0);
        let enabled = delta.is_some() || offset != 0;
        let hov = enabled && b.contains(mx, my);
        gpu.fill_squircle(b, 8.0, if hov { pal.accent_soft } else { pal.hover_wash });
        gpu.draw_text(
            label,
            b,
            11.5,
            600,
            if enabled { pal.text_primary } else { pal.text_muted },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        if enabled {
            frame.push_hit(b, UiAction::AdjustLyricsOffset(delta), true);
        }
    }
}

pub(super) fn render_lyrics_source_menu(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    w: f32,
    h: f32,
    frame: &mut UiFrame,
) {
    let Some((ax, ay, open_up)) = state.lyrics_source_menu else {
        return;
    };
    let mx = state.mouse_x;
    let my = state.mouse_y;
    frame.push_hit(
        RectF::new(0.0, 0.0, w, h),
        UiAction::CloseLyricsSourceMenu,
        false,
    );

    let items = LyricsSourcePref::ALL;
    let menu_w = 268.0f32;
    let header_h = 36.0f32;
    let row_h = 33.0f32;
    let timed = state.lyrics_lines.iter().any(|l| l.start.is_some());
    let offset_h = if timed { 76.0f32 } else { 0.0 };
    let menu_h = header_h + (items.len() as f32) * row_h + 12.0 + offset_h;

    let px = if open_up {
        (ax - menu_w).clamp(16.0, (w - menu_w - 16.0).max(16.0))
    } else {
        ax.clamp(16.0, (w - menu_w - 16.0).max(16.0))
    };
    let py = if open_up {
        (ay - menu_h).clamp(48.0, (h - menu_h - 16.0).max(48.0))
    } else if ay + menu_h > h - 18.0 {
        (ay - menu_h - 36.0).clamp(48.0, (h - menu_h - 16.0).max(48.0))
    } else {
        ay.clamp(48.0, (h - menu_h - 16.0).max(48.0))
    };
    let mr = RectF::new(px, py + menu_rise(state), menu_w, menu_h);

    draw_menu_panel(gpu, pal, mr, frame);

    gpu.draw_text(
        "選擇歌詞來源",
        RectF::new(mr.x + 14.0, mr.y + 8.0, menu_w - 28.0, 22.0),
        12.0,
        700,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.fill_squircle(
        RectF::new(mr.x + 12.0, mr.y + header_h - 1.0, menu_w - 24.0, 1.0),
        0.5,
        pal.border_subtle,
    );

    let mut cy = mr.y + header_h + 5.0;
    for pref in items {
        let rr = RectF::new(mr.x + 7.0, cy, menu_w - 14.0, row_h);
        let active = state.lyrics_source_pref == pref;
        let hov = rr.contains(mx, my);
        if active {
            gpu.fill_squircle(rr, 9.0, pal.accent_soft);
        } else if hov {
            gpu.fill_squircle(rr, 9.0, pal.hover_wash);
        }
        let dot_c = if active { pal.accent_ink } else { pal.text_muted };
        gpu.fill_squircle(
            RectF::new(rr.x + 11.0, rr.y + (rr.h - 6.0) * 0.5, 6.0, 6.0),
            3.0,
            if active {
                dot_c
            } else {
                color_rgba(if pal.is_light { 0x0f172a } else { 0xffffff }, 0.22)
            },
        );
        gpu.draw_text(
            pref.label(),
            RectF::new(rr.x + 24.0, rr.y, rr.w - 48.0, rr.h),
            12.5,
            if active { 700 } else { 500 },
            if active { pal.text_primary } else { pal.text_secondary },
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        if active {
            gpu.draw_text(
                "✓",
                RectF::new(rr.right() - 24.0, rr.y, 16.0, rr.h),
                12.0,
                700,
                pal.accent_ink,
                false,
                DWRITE_TEXT_ALIGNMENT_TRAILING,
                false,
            );
        }
        frame.push_hit(rr, UiAction::SetLyricsSourcePref(pref), true);
        cy += row_h;
    }
    if timed {
        let r = RectF::new(mr.x + 12.0, cy + 6.0, menu_w - 24.0, offset_h - 6.0);
        render_lyrics_offset_rows(gpu, state, pal, r, frame);
    }
}
