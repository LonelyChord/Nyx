use super::*;

pub(super) fn render_topbar(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    w: f32,
    frame: &mut UiFrame,
    alpha: f32,
) {
    let mx = state.mouse_x;
    let my = state.mouse_y;

    // Window drag caption region (between sidebar and right window buttons)
    let drag_r = RectF::new(SIDEBAR_W, 0.0, (w - SIDEBAR_W - 140.0).max(100.0), TOPBAR_H);
    frame.drag_caption_rect = drag_r;

    // Back button for drill-in pages. It lives in the topbar so scrolled content never runs under it.
    let back_a = smoothstep01(1.0 - state.imm_anim / 0.38) * alpha;
    if matches!(state.active_view, ActiveView::Detail | ActiveView::Artist)
        && !state.nav_history.is_empty()
        && back_a > 0.05
    {
        let br = RectF::new(SIDEBAR_W + 8.0, 8.0, 30.0, 28.0);
        if br.contains(mx, my) {
            let mut wash = pal.hover_wash;
            wash.a *= back_a;
            gpu.fill_squircle(br, 8.0, wash);
        }
        let mut ic_c = pal.text_primary;
        ic_c.a *= back_a;
        gpu.set_brush(ic_c);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            Icon::Back,
            br.x + 15.0,
            br.y + 14.0,
            15.0,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(br, UiAction::Back, true);
    }

    // Centered Now Playing title
    if let Some(ref np) = state.snap.now_playing {
        if !np.title.is_empty() {
            let mut tc = pal.text_primary;
            tc.a *= alpha;
            gpu.draw_text(
                &np.title,
                RectF::new(SIDEBAR_W + 40.0, 0.0, (w - SIDEBAR_W - 220.0).max(120.0), TOPBAR_H),
                12.5,
                600,
                tc,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
        }
    }

    // Audio quality waveform icon + Min / Max / Close buttons
    let mut rx = w - 12.0;
    let btns = [
        (Icon::WinClose, UiAction::WinClose, true),
        (Icon::WinMax, UiAction::WinMax, false),
        (Icon::WinMin, UiAction::WinMin, false),
    ];
    for (ic, act, is_close) in btns {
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
        let mut ic_c = if hov && is_close {
            color_rgba(0xffffff, 1.0)
        } else {
            pal.text_secondary
        };
        ic_c.a *= alpha;
        gpu.set_brush(ic_c);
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

    // Platform-aware topbar status pill:
    // - Spotify: clickable Spotify Connect Device Switcher pill
    // - Apple Music: live Lossless / Hi-Res / AAC audio quality badge + waveform icon
    if state.active_platform == ActivePlatform::Spotify {
        if spotify_api::is_authorized() {
            let soloist_ready = matches!(state.soloist_status, SoloistStatus::Ready);
            let soloist_pair = matches!(state.soloist_status, SoloistStatus::WaitingPair);
            let soloist_busy = matches!(
                state.soloist_status,
                SoloistStatus::Downloading | SoloistStatus::Starting
            );
            let embedded_ready = matches!(state.sp_engine_status, EmbeddedPlayerStatus::Connected(_));
            let embedded_busy = matches!(
                state.sp_engine_status,
                EmbeddedPlayerStatus::Authorizing | EmbeddedPlayerStatus::Connecting
            );
            let sp_q_short =
                spotify_soloist::quality_short_label(&state.settings.spotify_audio_quality);
            let dev_name: String = if soloist_ready {
                format!("Nyx Soloist · {sp_q_short}")
            } else if soloist_pair {
                "待配對 Nyx Soloist".to_string()
            } else if soloist_busy {
                "啟動 Soloist…".to_string()
            } else {
                state
                    .spotify_active_device
                    .as_ref()
                    .map(|d| d.name.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(if embedded_ready {
                        "Nyx (PC) 就緒"
                    } else if embedded_busy {
                        "連線中…"
                    } else {
                        "選擇播放裝置"
                    })
                    .to_string()
            };
            let pill_txt = format!("{dev_name} ▾");
            let pw = (gpu.measure_text(&pill_txt, 11.0, 600) + 34.0).min(224.0);
            let pr = RectF::new(rx - pw - 6.0, 10.0, pw, 24.0);
            let hov = pr.contains(mx, my) || state.spotify_device_menu_open;
            let bg = if hov {
                color_rgba(SPOTIFY_GREEN, if pal.is_light { 0.22 } else { 0.30 } * alpha)
            } else {
                color_rgba(SPOTIFY_GREEN, if pal.is_light { 0.13 } else { 0.18 } * alpha)
            };
            gpu.fill_squircle(pr, 12.0, bg);
            gpu.stroke_squircle(
                pr,
                12.0,
                color_rgba(SPOTIFY_GREEN, if hov { 0.72 } else { 0.42 } * alpha),
                1.0,
            );
            let dot_col = if soloist_ready || state.spotify_active_device.is_some() || embedded_ready {
                color_rgba(SPOTIFY_GREEN, alpha)
            } else if soloist_pair || soloist_busy || embedded_busy {
                color_rgba(0xf59e0b, alpha)
            } else {
                pal.text_muted
            };
            gpu.fill_squircle(RectF::new(pr.x + 10.0, pr.y + 8.5, 7.0, 7.0), 3.5, dot_col);
            let mut tc = if pal.is_light {
                color_rgba(0x0d5c2b, alpha)
            } else {
                color_rgba(0xbef7cf, alpha)
            };
            tc.a = alpha;
            gpu.draw_text(
                &pill_txt,
                RectF::new(pr.x + 22.0, pr.y, pr.w - 34.0, pr.h),
                11.0,
                600,
                tc,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            frame.push_hit(pr, UiAction::ToggleSpotifyDeviceMenu, true);
            rx = pr.x - 6.0;
        }
    } else if state.snap.connected && state.snap.now_playing.is_some() {
        rx -= 30.0;
        let mut ac = pal.accent_ink;
        ac.a *= alpha;
        gpu.set_brush(ac);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            Icon::Waveform,
            rx + 14.0,
            22.0,
            15.0,
            &gpu.brush.clone().into(),
        );
        let q_badge = if let Some(ref fmt) = state.snap.audio_format {
            if let (Some(bd), Some(sr)) = (state.snap.bit_depth, state.snap.sample_rate) {
                let khz = (sr as f32) / 1000.0;
                if (khz - khz.round()).abs() < 0.05 {
                    format!("{fmt} {bd}b/{:.0}k", khz)
                } else {
                    format!("{fmt} {bd}b/{khz:.1}k")
                }
            } else {
                fmt.clone()
            }
        } else {
            match state.settings.audio_quality.as_str() {
                "aac" => "AAC".to_string(),
                "lossless" => "ALAC".to_string(),
                "atmos" => "Atmos".to_string(),
                _ => "Hi-Res".to_string(),
            }
        };
        if !q_badge.is_empty() {
            let bw = (gpu.measure_text(&q_badge, 10.5, 600) + 16.0).clamp(42.0, 140.0);
            let br = RectF::new(rx - bw - 4.0, 12.0, bw, 20.0);
            let mut bg = pal.accent_soft;
            bg.a *= alpha;
            gpu.fill_squircle(br, 6.0, bg);
            gpu.draw_text(
                &q_badge,
                br,
                10.5,
                600,
                ac,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                true,
            );
            rx = br.x - 6.0;
        }
    }

    // Optional glowing Topbar Update Pill (only visible when a newer GitHub Release exists or is downloading!)
    match &state.update_status {
        UpdateStatus::Available(info) => {
            let txt = format!("↑ 更新 v{}", info.version);
            let pw = gpu.measure_text(&txt, 11.0, 700) + 24.0;
            let pr = RectF::new(rx - pw - 6.0, 10.0, pw, 24.0);
            let hov = pr.contains(mx, my);
            let mut bg = pal.accent_soft;
            bg.a = (if hov { 0.36 } else { 0.24 }) * alpha;
            let mut bd = pal.accent_ink;
            bd.a = (if hov { 0.85 } else { 0.55 }) * alpha;
            gpu.fill_squircle(pr, 12.0, bg);
            gpu.stroke_squircle(pr, 12.0, bd, 1.0);
            let mut tc = pal.accent_ink;
            tc.a *= alpha;
            gpu.draw_text(
                &txt,
                pr,
                11.0,
                700,
                tc,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(pr, UiAction::Nav(ActiveView::Settings), true);
        }
        UpdateStatus::Downloading(_, frac) => {
            let txt = format!("下載更新 {:.0}%", (frac * 100.0).clamp(0.0, 100.0));
            let pw = 104.0f32;
            let pr = RectF::new(rx - pw - 6.0, 10.0, pw, 24.0);
            let mut bg = pal.accent_soft;
            bg.a = 0.28 * alpha;
            gpu.fill_squircle(pr, 12.0, bg);
            let mut tc = pal.accent_ink;
            tc.a *= alpha;
            gpu.draw_text(
                &txt,
                pr,
                11.0,
                600,
                tc,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                true,
            );
            frame.push_hit(pr, UiAction::Nav(ActiveView::Settings), true);
        }
        _ => {}
    }
}

pub(super) fn render_sidebar_content(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    sb: RectF,
    frame: &mut UiFrame,
    alpha: f32,
) {
    let mx = state.mouse_x;
    let my = state.mouse_y;

    // Brand Logo + "Nyx"
    let mut bc = pal.accent_ink;
    bc.a *= alpha;
    gpu.set_brush(bc);
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        Icon::BrandLogo,
        28.0,
        24.0,
        22.0,
        &gpu.brush.clone().into(),
    );
    let mut tc = pal.text_primary;
    tc.a *= alpha;
    gpu.draw_text(
        "Nyx",
        RectF::new(46.0, 8.0, 120.0, 32.0),
        17.5,
        700,
        tc,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );

    // Dual-Platform Segmented Switcher (`Apple Music` | `Spotify`)
    let sw_r = RectF::new(14.0, 46.0, sb.w - 28.0, 32.0);
    gpu.fill_squircle(sw_r, 10.0, pal.input_bg);
    gpu.stroke_squircle(sw_r, 10.0, pal.border_subtle, 1.0);
    let seg_w = (sw_r.w - 6.0) * 0.5;
    let seg_h = sw_r.h - 6.0;
    let segs = [
        (
            RectF::new(sw_r.x + 3.0, sw_r.y + 3.0, seg_w, seg_h),
            ActivePlatform::AppleMusic,
            "Apple",
            APPLE_RED,
        ),
        (
            RectF::new(sw_r.x + 3.0 + seg_w, sw_r.y + 3.0, seg_w, seg_h),
            ActivePlatform::Spotify,
            "Spotify",
            SPOTIFY_GREEN,
        ),
    ];
    for (sr, plat, lbl, brand_hex) in segs {
        let active = state.active_platform == plat;
        let hov = sr.contains(mx, my);
        if active {
            gpu.fill_squircle(
                sr,
                7.5,
                color_rgba(
                    brand_hex,
                    if pal.is_light { 0.16 } else { 0.24 } * alpha,
                ),
            );
            gpu.stroke_squircle(sr, 7.5, color_rgba(brand_hex, 0.52 * alpha), 1.0);
        } else if hov {
            gpu.fill_squircle(sr, 7.5, pal.hover_wash);
        }
        let dot_a = if active { 0.96 } else if hov { 0.72 } else { 0.42 };
        gpu.fill_squircle(
            RectF::new(sr.x + 12.0, sr.y + (sr.h - 6.5) * 0.5, 6.5, 6.5),
            3.25,
            color_rgba(brand_hex, dot_a * alpha),
        );
        gpu.draw_text(
            lbl,
            RectF::new(sr.x + 22.0, sr.y, sr.w - 26.0, sr.h),
            12.0,
            if active { 700 } else { 500 },
            if active { pal.text_primary } else { pal.text_secondary },
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        frame.push_hit(sr, UiAction::SwitchPlatform(plat), true);
    }

    // Search Input Pill
    let search_r = RectF::new(14.0, 86.0, sb.w - 28.0, 34.0);
    let focused = state.focused_input == InputField::Search;
    gpu.fill_squircle(search_r, 10.0, pal.input_bg);
    gpu.stroke_squircle(
        search_r,
        10.0,
        if focused { pal.accent_ink } else { pal.border_subtle },
        if focused { 1.4 } else { 1.0 },
    );
    gpu.set_brush(pal.text_muted);
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        Icon::Search,
        search_r.x + 16.0,
        search_r.y + 17.0,
        14.0,
        &gpu.brush.clone().into(),
    );
    let text_r = RectF::new(search_r.x + 30.0, search_r.y, search_r.w - 38.0, search_r.h);
    let sel_id = fnv1a64("input:search", 1, 0);
    if focused && state.input_all_selected && !state.search_query.is_empty() {
        let mut hl = pal.accent_solid;
        hl.a = if pal.is_light { 0.30 } else { 0.44 };
        let len_u16 = state.search_query.encode_utf16().count();
        gpu.draw_text_selection_highlight(
            &state.search_query,
            text_r,
            12.5,
            400,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            0,
            len_u16,
            hl,
        );
    } else if let Some(ref sel) = state.text_selection {
        if sel.id == sel_id && sel.anchor != sel.caret && !state.search_query.is_empty() {
            let mut hl = pal.accent_solid;
            hl.a = if pal.is_light { 0.30 } else { 0.44 };
            gpu.draw_text_selection_highlight(
                &state.search_query,
                text_r,
                12.5,
                400,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                sel.anchor,
                sel.caret,
                hl,
            );
        }
    }
    let search_disp = if state.search_query.is_empty() {
        if focused { "" } else { "搜尋歌曲、藝人、專輯…" }
    } else {
        state.search_query.as_str()
    };
    gpu.draw_text(
        search_disp,
        text_r,
        12.5,
        400,
        if state.search_query.is_empty() { pal.text_muted } else { pal.text_primary },
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    if focused && !state.input_all_selected {
        let end_u16 = state.search_query.encode_utf16().count();
        gpu.draw_text_caret(
            &state.search_query,
            text_r,
            12.5,
            400,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            end_u16,
            pal.accent_ink,
        );
    }
    frame.push_hit(search_r, UiAction::FocusInput(InputField::Search), true);
    frame.push_selectable(
        sel_id,
        text_r,
        &state.search_query,
        12.5,
        400,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        true,
    );

    // Scrollable Sidebar Nav + Playlists area (stops cleanly above bottom User Pill)
    let list_r = RectF::new(0.0, 128.0, sb.w, (sb.h - 202.0).max(80.0));
    frame.sidebar_scroll_rect = list_r;

    gpu.push_clip(list_r);

    let mut y = list_r.y - state.sidebar_scroll.pos;
    let nav_items: &[(Option<&str>, &[(Icon, &str, ActiveView)])] = &[
        (
            None,
            &[
                (Icon::Home, "首頁", ActiveView::Home),
                (Icon::Discover, discover_labels(state.active_platform).0, ActiveView::Discover),
                (Icon::Search, "搜尋", ActiveView::Search),
            ],
        ),
        (
            Some("資料庫"),
            &[
                (Icon::Albums, "專輯", ActiveView::Albums),
                (Icon::Songs, "歌曲", ActiveView::Songs),
                (Icon::Recent, "最近播放", ActiveView::Recent),
            ],
        ),
        (
            Some("自訂"),
            &[(Icon::Settings, "外觀與設定", ActiveView::Settings)],
        ),
    ];

    for (sec_label, items) in nav_items {
        if let Some(lbl) = sec_label {
            y += 10.0;
            gpu.draw_text(
                lbl,
                RectF::new(22.0, y, sb.w - 36.0, 20.0),
                11.0,
                700,
                pal.text_muted,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            y += 22.0;
        }
        for &(icon, label, view) in *items {
            let row = RectF::new(12.0, y, sb.w - 24.0, 34.0);
            let is_act = state.active_view == view && !state.immersive_open;
            let hov = list_r.contains(mx, my) && row.contains(mx, my);
            if is_act {
                gpu.fill_squircle(
                    row,
                    10.0,
                    if pal.is_light { color_rgba(0xffffff, 0.90) } else { pal.accent_soft },
                );
            } else if hov {
                gpu.fill_squircle(row, 10.0, pal.hover_wash);
            }
            gpu.set_brush(if is_act { pal.accent_ink } else { pal.accent_ink });
            let ic_col = if is_act {
                if pal.is_light { pal.accent_ink } else { pal.text_primary }
            } else {
                pal.accent_ink
            };
            gpu.set_brush(ic_col);
            draw_icon(
                &gpu.dc,
                &gpu.d2d_factory,
                &gpu.round_stroke,
                icon,
                row.x + 19.0,
                row.y + 17.0,
                16.0,
                &gpu.brush.clone().into(),
            );
            gpu.draw_text(
                label,
                RectF::new(row.x + 36.0, row.y, row.w - 44.0, row.h),
                13.5,
                if is_act { 600 } else { 500 },
                if is_act { pal.text_primary } else { pal.text_secondary },
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            if row.bottom() >= list_r.y && row.y <= list_r.bottom() {
                frame.push_hit(row, UiAction::Nav(view), true);
            }
            y += 38.0;
        }
    }

    // Playlists section (always visible with '+' quick create button)
    y += 10.0;
    gpu.draw_text(
        "播放列表",
        RectF::new(22.0, y, sb.w - 64.0, 20.0),
        11.0,
        700,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let add_pl_r = RectF::new(sb.w - 34.0, y - 1.0, 22.0, 22.0);
    if add_pl_r.bottom() >= list_r.y && add_pl_r.y <= list_r.bottom() {
        let add_hov = list_r.contains(mx, my) && add_pl_r.contains(mx, my);
        if add_hov {
            gpu.fill_squircle(add_pl_r, 6.0, pal.hover_wash);
        }
        gpu.set_brush(if add_hov { pal.text_primary } else { pal.text_muted });
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            Icon::Plus,
            add_pl_r.x + 11.0,
            add_pl_r.y + 11.0,
            13.0,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(
            add_pl_r,
            UiAction::OpenPlaylistModal(PlaylistModalKind::Create { pending_track: None }),
            true,
        );
    }
    y += 22.0;

    if !state.playlists.is_empty() {
        let pls = state.playlists.clone();
        for pl in pls.iter() {
            let row = RectF::new(12.0, y, sb.w - 24.0, 34.0);
            if row.bottom() >= list_r.y && row.y <= list_r.bottom() {
                let hov = list_r.contains(mx, my) && row.contains(mx, my);
                if hov {
                    gpu.fill_squircle(row, 10.0, pal.hover_wash);
                }
                if !pl.artwork.is_empty() {
                    state.ensure_art_loaded(&pl.artwork);
                }
                let art_r = RectF::new(row.x + 8.0, row.y + 6.0, 22.0, 22.0);
                let sb_key = format!("sb:{}", pl.id);
                state.card_rects.insert(sb_key.clone(), art_r);
                let hide_sb_art = state
                    .artwork_flight
                    .as_ref()
                    .is_some_and(|f| matches!(&f.target, FlightTarget::Card(k) if k == &sb_key));
                if !hide_sb_art {
                    gpu.draw_squircle_artwork(art_r, 5.0, &pl.artwork, pal.card_bg, pal.alpha);
                }
                gpu.draw_text(
                    &pl.name,
                    RectF::new(row.x + 38.0, row.y, row.w - 46.0, row.h),
                    13.0,
                    500,
                    pal.text_secondary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                frame.push_hit(
                    row,
                    UiAction::OpenCollection(pl.clone(), Some(sb_key)),
                    true,
                );
                frame.push_context(row, ContextTarget::Playlist(pl.clone()));
            }
            y += 36.0;
        }
    }

    let content_h = (y + state.sidebar_scroll.pos) - list_r.y;
    state.sidebar_scroll_max = (content_h - list_r.h).max(0.0);

    gpu.pop_clip();
}

pub(super) fn render_sidebar_user_pill(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    sb: RectF,
    frame: &mut UiFrame,
) {
    let pill = RectF::new(12.0, sb.h - 58.0, sb.w - 24.0, 46.0);
    let hov = pill.contains(state.mouse_x, state.mouse_y);

    // Shadow + True Optical Liquid Glass!
    gpu.draw_directional_shadow(pill, 14.0, 0.55, pal.is_light, None, 0.72);
    gpu.draw_liquid_glass(GlassParams {
        rect: pill,
        radius: 14.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.52 } else { 0.62 },
        refraction_px: 10.0,
        dispersion_px: 1.4,
        accent_rgb: pal.accent_solid_rgb,
        accent_mix: 0.25,
        extra_glow: if hov { 0.8 } else { 0.0 },
    });

    let (label, avatar_src, plat_dot) = if state.active_platform == ActivePlatform::Spotify {
        let sp = spotify_api::get_auth_snapshot();
        if spotify_api::is_authorized() {
            let nm = if !state.settings.display_name.trim().is_empty() {
                state.settings.display_name.trim().to_string()
            } else if !sp.user_name.is_empty() {
                sp.user_name
            } else {
                "Spotify".to_string()
            };
            let av = if !state.settings.avatar_url.trim().is_empty() {
                state.settings.avatar_url.trim().to_string()
            } else {
                sp.user_avatar
            };
            (nm, av, SPOTIFY_GREEN)
        } else {
            ("連結 Spotify".to_string(), String::new(), SPOTIFY_GREEN)
        }
    } else {
        let auth = am_api::get_auth_snapshot();
        if !am_api::is_authorized() {
            ("登入 Apple Music".to_string(), String::new(), APPLE_RED)
        } else {
            let nm = if !state.settings.display_name.trim().is_empty() {
                state.settings.display_name.trim().to_string()
            } else if !auth.user_name.is_empty() {
                auth.user_name.clone()
            } else {
                "Apple Music".to_string()
            };
            let av = if !state.settings.avatar_url.trim().is_empty() {
                state.settings.avatar_url.trim().to_string()
            } else {
                auth.user_avatar.clone()
            };
            (nm, av, APPLE_RED)
        }
    };
    if !avatar_src.is_empty() {
        state.ensure_art_loaded(&avatar_src);
    }

    let av_r = RectF::new(pill.x + 10.0, pill.y + 8.0, 30.0, 30.0);
    if !avatar_src.is_empty() && gpu.art_bitmaps.contains_key(&avatar_src) {
        gpu.draw_squircle_artwork(av_r, 15.0, &avatar_src, pal.card_bg, 1.0);
    } else {
        gpu.fill_squircle(av_r, 15.0, pal.card_hover);
        let init = label.chars().next().unwrap_or('N').to_string();
        gpu.draw_text(
            &init,
            av_r,
            13.0,
            700,
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
    }
    gpu.stroke_squircle(av_r, 15.0, pal.border_bright, 1.0);
    // Tiny platform status badge on avatar corner
    let dot_r = RectF::new(av_r.right() - 8.0, av_r.bottom() - 8.0, 9.0, 9.0);
    gpu.fill_squircle(dot_r, 4.5, color_rgba(plat_dot, 1.0));
    gpu.stroke_squircle(
        dot_r,
        4.5,
        color_rgba(if pal.is_light { 0xffffff } else { 0x101016 }, 0.95),
        1.4,
    );
    gpu.draw_text(
        &label,
        RectF::new(av_r.right() + 10.0, pill.y, pill.w - 58.0, pill.h),
        13.5,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    frame.push_hit(pill, UiAction::Nav(ActiveView::Settings), true);
}

/// Horizontal playbar layout: track info, transport + scrubber, actions + volume.
/// The side zones shrink towards the minimum window width and the centre takes what is left,
/// so the three zones never overlap.
struct PlaybarLayout {
    left_w: f32,
    vol_w: f32,
    zone_l: f32,
    zone_r: f32,
    cx: f32,
    bar_w: f32,
}

const PLAYBAR_ICON: f32 = 28.0;
const PLAYBAR_ICON_GAP: f32 = 2.0;
const PLAYBAR_TIME_W: f32 = 42.0;

fn playbar_layout(cap: RectF) -> PlaybarLayout {
    let roomy = ((cap.w - 672.0) / 288.0).clamp(0.0, 1.0);
    let left_w = lerp(178.0, 274.0, roomy);
    let vol_w = lerp(56.0, 88.0, roomy);
    let right_w = 16.0 + vol_w + 8.0 + PLAYBAR_ICON * 5.0 + PLAYBAR_ICON_GAP * 4.0;
    let zone_l = cap.x + 12.0 + left_w + 12.0;
    let zone_r = cap.right() - right_w - 12.0;
    // Centred in the capsule when there is room, otherwise nudged to stay inside its zone.
    let half_min = ((zone_r - zone_l) * 0.5).clamp(0.0, 180.0);
    let cx = (cap.x + cap.w * 0.5).max(zone_l + half_min).min(zone_r - half_min);
    let bar_w = (2.0 * ((cx - zone_l).min(zone_r - cx) - PLAYBAR_TIME_W - 6.0)).max(40.0);
    PlaybarLayout { left_w, vol_w, zone_l, zone_r, cx, bar_w }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playbar_zones_never_overlap() {
        // Capsule widths from the 960px minimum window up to the 960px capsule cap.
        for w in 672..=960 {
            let cap = RectF::new(250.0, 0.0, w as f32, 70.0);
            let l = playbar_layout(cap);
            let transport_half = 88.0f32 + 14.0;
            let scrubber_half = l.bar_w * 0.5 + 6.0 + PLAYBAR_TIME_W;
            let half = transport_half.max(scrubber_half);
            assert!(l.cx - half >= l.zone_l - 0.01, "left overlap at {w}");
            assert!(l.cx + half <= l.zone_r + 0.01, "right overlap at {w}");
            assert!(l.bar_w >= 120.0, "scrubber too short at {w}: {}", l.bar_w);
        }
    }
}

// ---- Floating Optical Liquid Glass Playbar Capsule (up to 960×70, Live Content Refraction!) ----

pub(super) fn render_playbar_capsule(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    stage: RectF,
    frame: &mut UiFrame,
) {
    let cap_w = (stage.w - 36.0).min(960.0);
    let cap_h = 70.0f32;
    let cap_x = stage.x + (stage.w - cap_w) * 0.5;
    let cap_y = stage.bottom() - cap_h - 16.0;
    let cap = RectF::new(cap_x, cap_y, cap_w, cap_h);
    let mx = state.mouse_x;
    let my = state.mouse_y;

    // Zero-top-halo elevation shadow + TRUE AM-Light Optical Liquid Glass refracting live content!
    gpu.draw_directional_shadow(cap, 22.0, 0.85, pal.is_light, None, 0.90);
    gpu.draw_liquid_glass(GlassParams {
        rect: cap,
        radius: 22.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.46 } else { 0.54 },
        refraction_px: 14.0,
        dispersion_px: 1.8,
        accent_rgb: pal.accent_solid_rgb,
        accent_mix: 0.30,
        extra_glow: 0.15,
    });
    // Occlude entire playbar capsule so clicks NEVER bleed through to cards behind it!
    frame.push_hit(cap, UiAction::Occlude, false);

    let PlaybarLayout { left_w, vol_w, cx, bar_w, .. } = playbar_layout(cap);
    let (icon_sz, icon_gap, time_w) = (PLAYBAR_ICON, PLAYBAR_ICON_GAP, PLAYBAR_TIME_W);

    // Left: Artwork + Title/Artist (subtle pill background shown ONLY on hover!)
    let left_pill = RectF::new(cap.x + 12.0, cap.y + 9.0, left_w, 52.0);
    let info_w = left_w - 68.0;
    if left_pill.contains(mx, my) {
        gpu.fill_squircle(
            left_pill,
            12.0,
            if pal.is_light { color_rgba(0xffffff, 0.56) } else { color_rgba(0xffffff, 0.09) },
        );
    }
    let art_r = RectF::new(left_pill.x + 5.0, left_pill.y + 4.0, 44.0, 44.0);
    state.rect_dock_cover = Some(art_r);
    let art_url = state.current_art_url();
    let hide_dock = state.artwork_flight.as_ref().is_some_and(|f| {
        matches!(
            f.target,
            FlightTarget::DockCover | FlightTarget::ImmersiveCover
        )
    });
    if !hide_dock {
        gpu.draw_squircle_artwork(art_r, 9.0, &art_url, pal.card_bg, pal.alpha);
    }

    let np = state.snap.now_playing.as_ref();
    let title = np.map(|t| t.title.as_str()).unwrap_or("尚未播放");
    let has_artist = np.is_some_and(|t| !t.artist.trim().is_empty());
    let artist = np
        .map(|t| t.artist.as_str())
        .unwrap_or("點選任一曲目開始播放");
    let artist_r = RectF::new(art_r.right() + 10.0, left_pill.y + 27.0, info_w, 18.0);
    let artist_hov = has_artist && artist_r.contains(mx, my);
    gpu.draw_text(
        title,
        RectF::new(art_r.right() + 10.0, left_pill.y + 7.0, info_w, 20.0),
        13.0,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        artist,
        artist_r,
        11.5,
        if artist_hov { 600 } else { 400 },
        if artist_hov { pal.accent_ink } else { pal.text_secondary },
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    frame.push_hit(left_pill, UiAction::ToggleImmersive, true);
    if let Some(cur_tr) = np.cloned() {
        frame.push_context(left_pill, ContextTarget::Track(cur_tr, TrackOrigin::None));
    }
    if has_artist {
        frame.push_hit(
            artist_r,
            UiAction::OpenArtist {
                name: artist.to_string(),
                id: None,
            },
            true,
        );
    }

    // Center: Transport Controls + 240Hz Draggable Scrubber with Tabular Numerals
    let ty = cap.y + 23.0;
    let play_scale = state.play_press_spring.pos;
    let trans_btns = [
        (cx - 88.0, 28.0, Icon::Shuffle, 15.0, state.snap.shuffle_mode > 0, UiAction::ToggleShuffle),
        (cx - 46.0, 30.0, Icon::Prev, 17.0, false, UiAction::Prev),
        (
            cx,
            36.0,
            if state.snap.playing { Icon::Pause } else { Icon::Play },
            22.0 * play_scale,
            false,
            UiAction::TogglePlay,
        ),
        (cx + 46.0, 30.0, Icon::Next, 17.0, false, UiAction::Next),
        (
            cx + 88.0,
            28.0,
            if state.snap.repeat_mode == 1 { Icon::RepeatOne } else { Icon::Repeat },
            15.0,
            state.snap.repeat_mode > 0,
            UiAction::CycleRepeat,
        ),
    ];
    for (bx, bsz, ic, isz, lit, act) in trans_btns {
        let br = RectF::new(bx - bsz * 0.5, ty - bsz * 0.5, bsz, bsz);
        if br.contains(mx, my) {
            gpu.fill_squircle(br, bsz * 0.5, pal.hover_wash);
        }
        let col = if lit {
            pal.accent_ink
        } else if matches!(ic, Icon::Play | Icon::Pause | Icon::Prev | Icon::Next) {
            pal.text_primary
        } else {
            pal.text_secondary
        };
        gpu.set_brush(col);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            ic,
            bx,
            ty,
            isz,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(br, act, true);
    }

    // Progress Bar + `tnum` timestamps
    let pos = state.smooth_position_sec();
    let dur = state.snap.duration_sec;
    let pct = if dur > 0.0 {
        (pos / dur).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };

    let bar_x = cx - bar_w * 0.5;
    let bar_y = cap.y + 44.0;
    let bar_hit = RectF::new(bar_x, bar_y, bar_w, 18.0);
    state.rect_dock_seek = Some(bar_hit);

    gpu.draw_text(
        &format_time(pos),
        RectF::new(bar_x - 6.0 - time_w, bar_y, time_w, 18.0),
        11.0,
        400,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        true,
    );
    let rem_str = if state.show_remaining_time && dur > 0.0 {
        format!("-{}", format_time((dur - pos).max(0.0)))
    } else {
        format_time(dur)
    };
    let rem_r = RectF::new(bar_x + bar_w + 6.0, bar_y, time_w, 18.0);
    gpu.draw_text(
        &rem_str,
        rem_r,
        11.0,
        400,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        true,
    );
    frame.push_hit(rem_r, UiAction::ToggleTimeMode, true);

    draw_slider(
        gpu,
        bar_hit,
        pct,
        4.5,
        11.0,
        pal.slider_track,
        pal.slider_fill,
        pal.play_knob,
        bar_hit.contains(mx, my) || state.drag_target == DragTarget::DockSeek,
    );
    frame.push_hit(bar_hit, UiAction::StartDrag(DragTarget::DockSeek), true);

    // Right: Heart | Lyrics | Queue | Mute | Volume Bar
    let vol_r = RectF::new(cap.right() - 16.0 - vol_w, cap.y + 26.0, vol_w, 18.0);
    state.rect_dock_vol = Some(vol_r);
    let vol_pct = state.snap.volume.clamp(0.0, 1.0) as f32;
    draw_slider(
        gpu,
        vol_r,
        vol_pct,
        4.0,
        10.5,
        pal.slider_track,
        pal.slider_fill,
        pal.play_knob,
        vol_r.contains(mx, my) || state.drag_target == DragTarget::DockVol,
    );
    frame.push_hit(vol_r, UiAction::StartDrag(DragTarget::DockVol), true);

    let mut ix = vol_r.x - 8.0;
    let np_for_menu = state.snap.now_playing.clone();
    let right_btns = [
        (
            if vol_pct <= 0.01 {
                Icon::VolumeMute
            } else if vol_pct < 0.5 {
                Icon::VolumeLow
            } else {
                Icon::VolumeHigh
            },
            false,
            UiAction::ToggleMute,
        ),
        (
            Icon::Queue,
            state.immersive_open && state.immersive_tab == ImmersiveTab::Queue,
            UiAction::SetImmersiveTab(ImmersiveTab::Queue),
        ),
        (
            Icon::Lyrics,
            state.immersive_open && state.immersive_tab == ImmersiveTab::Lyrics,
            UiAction::SetImmersiveTab(ImmersiveTab::Lyrics),
        ),
        (
            if state.is_loved { Icon::HeartFilled } else { Icon::Heart },
            state.is_loved,
            UiAction::ToggleLove,
        ),
    ];
    for (ic, lit, act) in right_btns {
        ix -= icon_sz;
        let br = RectF::new(ix, cap.y + 21.0, icon_sz, icon_sz);
        if br.contains(mx, my) {
            gpu.fill_squircle(br, 14.0, pal.hover_wash);
        } else if lit && !matches!(ic, Icon::HeartFilled) {
            gpu.fill_squircle(br, 14.0, pal.accent_soft);
        }
        let col = if matches!(ic, Icon::HeartFilled) {
            color_rgba(HEART_PINK, 1.0)
        } else if lit {
            pal.accent_ink
        } else {
            pal.text_secondary
        };
        gpu.set_brush(col);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            ic,
            br.x + 14.0,
            br.y + 14.0,
            15.0,
            &gpu.brush.clone().into(),
        );
        // Clicking Queue/Lyrics icon when closed opens Immersive on that tab;
        // clicking it while the OTHER tab is open switches tabs (previously
        // Lyrics closed the whole overlay); clicking the active tab closes.
        let final_act = match act {
            UiAction::SetImmersiveTab(tab) => {
                if state.immersive_open && state.immersive_tab == tab {
                    UiAction::SetImmersive(false)
                } else {
                    UiAction::SetImmersiveTab(tab)
                }
            }
            other => other,
        };
        frame.push_hit(br, final_act, true);
        ix -= icon_gap;
    }
    if let Some(cur_tr) = np_for_menu {
        ix -= icon_sz;
        let mr = RectF::new(ix, cap.y + 21.0, icon_sz, icon_sz);
        if mr.contains(mx, my) {
            gpu.fill_squircle(mr, 14.0, pal.hover_wash);
        }
        gpu.set_brush(if mr.contains(mx, my) { pal.text_primary } else { pal.text_secondary });
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            Icon::More,
            mr.x + 14.0,
            mr.y + 14.0,
            15.0,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(
            mr,
            UiAction::OpenTrackMenu(cur_tr, mr.x, mr.y - 6.0, TrackOrigin::None),
            true,
        );
    }
}
