use super::pages::{render_search_field, search_page_visible, SearchField};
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
    let sb_w = sidebar_w(state);
    let drag_r = RectF::new(sb_w, 0.0, (w - sb_w - 120.0).max(100.0), TOPBAR_H);
    frame.drag_caption_rect = drag_r;

    // Back button for drill-in pages. It lives in the topbar so scrolled content never runs under it.
    let back_a = smoothstep01(1.0 - state.imm_anim / 0.38) * alpha;
    if matches!(state.active_view, ActiveView::Detail | ActiveView::Artist)
        && !state.nav_history.is_empty()
        && back_a > 0.05
    {
        let br = RectF::new(sb_w + 8.0, 8.0, 30.0, 28.0);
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

    let mut rx = render_window_buttons(gpu, state, pal, w, frame, alpha);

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
            } else if let SoloistStatus::Reconnecting(n) = state.soloist_status {
                format!("Soloist 重連中 · {n}/5")
            } else if matches!(state.soloist_status, SoloistStatus::Error(_)) {
                "Soloist 連線失敗".to_string()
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
            rx = pr.x;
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
            rx = pr.x;
        }
        _ => {}
    }

    // Now Playing title: centred in the bar, or moved left as far as the buttons require.
    // The moon style leaves it to its playbar, which is always in full view.
    if pal.flat || state.immersive_open {
        return;
    }
    if let Some(np) = state.snap.now_playing.as_ref().filter(|t| !t.title.is_empty()) {
        let (left, right) = (sb_w + 46.0, rx - 14.0);
        let tw = (gpu.measure_text(&np.title, 12.5, 600) + 6.0).min((right - left).max(0.0));
        let tx = ((sb_w + w - 140.0) * 0.5 - tw * 0.5).min(right - tw).max(left);
        let swap = text_swap(state);
        let mut tc = swap.color(pal.text_primary);
        tc.a *= alpha;
        gpu.draw_text(
            &np.title,
            swap.rect(RectF::new(tx, 0.0, tw, TOPBAR_H)),
            12.5,
            600,
            tc,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
    }
}

/// Close, maximise, minimise, mini player and sleep timer. Returns the left end of the row.
pub(super) fn render_window_buttons(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    w: f32,
    frame: &mut UiFrame,
    alpha: f32,
) -> f32 {
    let mx = state.mouse_x;
    let my = state.mouse_y;
    // Min / Max / Close buttons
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

    // Mini player and sleep timer
    rx -= 38.0;
    let mini_r = RectF::new(rx, 8.0, 30.0, 28.0);
    let sleep_label = state.sleep_label();
    let sleep_text_w = sleep_label
        .as_deref()
        .map_or(0.0, |t| gpu.measure_text(t, 11.0, 600) + 8.0);
    rx -= 34.0 + sleep_text_w;
    let sleep_r = RectF::new(rx, 8.0, 30.0 + sleep_text_w, 28.0);
    let sleep_on = sleep_label.is_some();
    for (r, icon, lit, action) in [
        (mini_r, Icon::MiniPlayer, false, UiAction::SetMiniMode(true)),
        (
            sleep_r,
            Icon::Moon,
            sleep_on || state.sleep_menu.is_some(),
            UiAction::ToggleSleepMenu(sleep_r.right(), sleep_r.bottom() + 6.0),
        ),
    ] {
        let mut bg = if sleep_on && lit { pal.accent_soft } else { pal.hover_wash };
        bg.a *= alpha;
        if lit || r.contains(mx, my) {
            gpu.fill_squircle(r, 8.0, bg);
        }
        let mut c = if lit { pal.accent_ink } else { pal.text_secondary };
        c.a *= alpha;
        gpu.set_brush(c);
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            icon,
            r.x + 15.0,
            r.y + 14.0,
            15.0,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(r, action, true);
    }
    if let Some(ref label) = sleep_label {
        let mut c = pal.accent_ink;
        c.a *= alpha;
        gpu.draw_text(
            label,
            RectF::new(sleep_r.x + 27.0, sleep_r.y, sleep_text_w + 2.0, sleep_r.h),
            11.0,
            600,
            c,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            true,
        );
    }
    rx - 2.0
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
    // `rail` runs from 0 (full sidebar) to 1 (icons only). Text is gone early on the way
    // there, so nothing is squeezed while the width changes.
    let rail = state.sidebar_anim;
    let text_a = smoothstep01(1.0 - rail / 0.35);
    let show_text = text_a > 0.01;
    let lab = pal.scaled(text_a);
    let is_rail = rail > 0.6;
    let pad = lerp(14.0, 10.0, rail);
    // Icons head straight for the middle of the finished rail, not of the current width,
    // which would carry them across the text and back.
    let rail_mid = SIDEBAR_RAIL_W * 0.5;

    // Collapse / expand button; on the rail it takes the place of the logo.
    let toggle_r = RectF::new(lerp(SIDEBAR_W - 40.0, (SIDEBAR_RAIL_W - 30.0) * 0.5, rail), 10.0, 30.0, 28.0);
    let toggle_hov = toggle_r.contains(mx, my);
    if toggle_hov {
        gpu.fill_squircle(toggle_r, 8.0, pal.hover_wash);
        let text = if state.settings.sidebar_collapsed { "展開側欄 (Ctrl+B)" } else { "收合側欄 (Ctrl+B)" };
        frame.tooltip = Some((toggle_r, text.to_string()));
    }
    gpu.set_brush(if toggle_hov { pal.text_primary } else { pal.text_muted });
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        Icon::Sidebar,
        toggle_r.x + 15.0,
        toggle_r.y + 14.0,
        16.0,
        &gpu.brush.clone().into(),
    );
    frame.push_hit(toggle_r, UiAction::ToggleSidebar, true);

    // Brand Logo + "Nyx"
    let mut bc = lab.accent_ink;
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
    let mut tc = lab.text_primary;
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
    // On the rail its two halves sit on top of each other.
    let sw_r = RectF::new(pad, 46.0, sb.w - pad * 2.0, lerp(32.0, 66.0, rail));
    gpu.fill_squircle(sw_r, 10.0, pal.input_bg);
    gpu.stroke_squircle(sw_r, 10.0, pal.border_subtle, 1.0);
    let half_w = (sw_r.w - 6.0) * 0.5;
    let seg_w = lerp(half_w, half_w * 2.0, rail);
    let seg_h = lerp(26.0, 30.0, rail);
    let segs = [
        (
            RectF::new(sw_r.x + 3.0, sw_r.y + 3.0, seg_w, seg_h),
            ActivePlatform::AppleMusic,
            "Apple",
            Icon::AppleMusic,
            APPLE_RED,
        ),
        (
            RectF::new(sw_r.x + 3.0 + half_w * (1.0 - rail), sw_r.y + 3.0 + 30.0 * rail, seg_w, seg_h),
            ActivePlatform::Spotify,
            "Spotify",
            Icon::Spotify,
            SPOTIFY_GREEN,
        ),
    ];
    for (sr, plat, lbl, icon, brand_hex) in segs {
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
        if hov && is_rail {
            let name = if plat == ActivePlatform::Spotify { "Spotify" } else { "Apple Music" };
            frame.tooltip = Some((sr, name.to_string()));
        }
        if show_text {
            gpu.fill_squircle(
                RectF::new(sr.x + 12.0, sr.y + (sr.h - 6.5) * 0.5, 6.5, 6.5),
                3.25,
                color_rgba(brand_hex, dot_a * alpha * text_a),
            );
        }
        let icon_a = smoothstep01((rail - 0.35) / 0.65);
        if icon_a > 0.01 {
            let c = pal.scaled(icon_a);
            gpu.set_brush(if active {
                color_rgba(brand_hex, alpha * icon_a)
            } else if hov {
                c.text_primary
            } else {
                c.text_muted
            });
            draw_icon(
                &gpu.dc,
                &gpu.d2d_factory,
                &gpu.round_stroke,
                icon,
                sr.x + sr.w * 0.5,
                sr.y + sr.h * 0.5,
                18.0,
                &gpu.brush.clone().into(),
            );
        }
        if show_text {
            gpu.draw_text(
                lbl,
                RectF::new(sr.x + 22.0, sr.y, sr.w - 26.0, sr.h),
                12.0,
                if active { 700 } else { 500 },
                if active { lab.text_primary } else { lab.text_secondary },
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
        }
        frame.push_hit(sr, UiAction::SwitchPlatform(plat), true);
    }

    // Search box. The rail has no room for it, and its search button opens the page that has one.
    if show_text {
        let rect = RectF::new(pad, 86.0, sb.w - pad * 2.0, 34.0);
        render_search_field(
            gpu,
            state,
            lab,
            SearchField {
                rect,
                clip: rect,
                input: InputField::Search,
                id: "input:search",
                placeholder: "搜尋歌曲、藝人、專輯…",
                text_size: 12.5,
                passive: search_page_visible(state),
                on_clear: None,
            },
            frame,
        );
    }

    // Scrollable Sidebar Nav + Playlists area (stops cleanly above bottom User Pill)
    let list_y = lerp(128.0, 122.0, rail);
    let list_r = RectF::new(0.0, list_y, sb.w, (sb.h - 74.0 - list_y).max(80.0));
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

    if !pal.flat {
        // The highlight slides to the current entry, so it is drawn before all of them.
        let mut entry = None;
        let mut row_y = 0.0;
        for (sec_label, items) in nav_items {
            if sec_label.is_some() {
                row_y += 10.0 + lerp(22.0, 12.0, rail);
            }
            for &(_, _, view) in *items {
                if state.active_view == view && !state.immersive_open {
                    entry = Some(row_y);
                }
                row_y += 38.0;
            }
        }
        let (pill_y, a) = state.nav_pill_at(entry);
        if a > 0.0 {
            let mut c = if pal.is_light { color_rgba(0xffffff, 0.90) } else { pal.accent_soft };
            c.a *= a;
            gpu.fill_squircle(RectF::new(12.0, y + pill_y, sb.w - 24.0, 34.0), 10.0, c);
        }
    }

    for (sec_label, items) in nav_items {
        if let Some(lbl) = sec_label {
            y += 10.0;
            if show_text {
                gpu.draw_text(
                    lbl,
                    RectF::new(22.0, y, sb.w - 36.0, 20.0),
                    11.0,
                    700,
                    lab.text_muted,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
            } else {
                // On the rail a line stands in for the heading.
                let line = RectF::new(rail_mid - 12.0, y + 5.0, 24.0, 1.0);
                gpu.fill_squircle(line, 0.5, pal.scaled(rail).border_bright);
            }
            // The rail has no headings to leave room for.
            y += lerp(22.0, 12.0, rail);
        }
        for &(icon, label, view) in *items {
            let row = RectF::new(12.0, y, sb.w - 24.0, 34.0);
            let is_act = state.active_view == view && !state.immersive_open;
            let hov = list_r.contains(mx, my) && row.contains(mx, my);
            if is_act && pal.flat {
                gpu.fill_squircle(row, 10.0, pal.accent_soft);
            }
            let lit = state.hover_fade(label, hov && !is_act);
            if lit > 0.0 {
                gpu.fill_squircle(row, 10.0, pal.scaled(lit).hover_wash);
            }
            if hov && is_rail {
                frame.tooltip = Some((row, label.to_string()));
            }
            let ic_col = if pal.flat {
                if is_act { pal.accent_ink } else { pal.text_secondary }
            } else if is_act && !pal.is_light {
                pal.text_primary
            } else {
                pal.accent_ink
            };
            gpu.set_brush(ic_col);
            draw_icon(
                &gpu.dc,
                &gpu.d2d_factory,
                &gpu.round_stroke,
                icon,
                lerp(row.x + 19.0, rail_mid, rail),
                row.y + 17.0,
                lerp(16.0, 18.0, rail),
                &gpu.brush.clone().into(),
            );
            if show_text {
                gpu.draw_text(
                    label,
                    RectF::new(row.x + 36.0, row.y, row.w - 44.0, row.h),
                    13.5,
                    if is_act { 600 } else { 500 },
                    if is_act { lab.text_primary } else { lab.text_secondary },
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
            }
            if row.bottom() >= list_r.y && row.y <= list_r.bottom() {
                frame.push_hit(row, UiAction::Nav(view), true);
            }
            y += 38.0;
        }
    }

    // Playlists section (always visible with '+' quick create button)
    y += 10.0;
    if show_text {
        gpu.draw_text(
            "播放列表",
            RectF::new(22.0, y, sb.w - 64.0, 20.0),
            11.0,
            700,
            lab.text_muted,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
    }
    let add_w = lerp(22.0, 30.0, rail);
    let add_pl_r = RectF::new(lerp(SIDEBAR_W - 34.0, rail_mid - 15.0, rail), y - 1.0, add_w, 22.0);
    if add_pl_r.bottom() >= list_r.y && add_pl_r.y <= list_r.bottom() {
        let add_hov = list_r.contains(mx, my) && add_pl_r.contains(mx, my);
        if add_hov {
            gpu.fill_squircle(add_pl_r, 6.0, pal.hover_wash);
            frame.tooltip = Some((add_pl_r, "建立新播放列表".to_string()));
        }
        gpu.set_brush(if add_hov { pal.text_primary } else { pal.text_muted });
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            Icon::Plus,
            add_pl_r.x + add_w * 0.5,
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
    y += lerp(22.0, 26.0, rail);

    if !state.playlists.is_empty() {
        let pls = state.playlists.clone();
        for pl in pls.iter() {
            let row = RectF::new(12.0, y, sb.w - 24.0, 34.0);
            if row.bottom() >= list_r.y && row.y <= list_r.bottom() {
                let hov = list_r.contains(mx, my) && row.contains(mx, my);
                let lit = state.hover_fade(&pl.id, hov);
                if lit > 0.0 {
                    gpu.fill_squircle(row, 10.0, pal.scaled(lit).hover_wash);
                }
                if hov && is_rail {
                    frame.tooltip = Some((row, pl.name.clone()));
                }
                if !pl.artwork.is_empty() {
                    state.ensure_art_loaded(&pl.artwork);
                }
                let art_sz = lerp(22.0, 26.0, rail);
                let art_r = RectF::new(
                    lerp(row.x + 8.0, rail_mid - 13.0, rail),
                    row.y + (row.h - art_sz) * 0.5,
                    art_sz,
                    art_sz,
                );
                let sb_key = format!("sb:{}", pl.id);
                state.card_rects.insert(sb_key.clone(), art_r);
                let hide_sb_art = state
                    .artwork_flight
                    .as_ref()
                    .is_some_and(|f| matches!(&f.target, FlightTarget::Card(k) if k == &sb_key));
                if !hide_sb_art {
                    gpu.draw_squircle_artwork(art_r, 5.0, &pl.artwork, pal.card_bg, pal.alpha);
                }
                if show_text {
                    gpu.draw_text(
                        &pl.name,
                        RectF::new(row.x + 38.0, row.y, row.w - 46.0, row.h),
                        13.0,
                        500,
                        lab.text_secondary,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                }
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
    // The rail is shorter than the full list, so the old position may be past its end.
    if state.sidebar_scroll.target > state.sidebar_scroll_max {
        state.sidebar_scroll.set_target(state.sidebar_scroll_max);
    }

    gpu.pop_clip();
}

pub(super) fn render_sidebar_user_pill(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    sb: RectF,
    frame: &mut UiFrame,
) {
    let rail = state.sidebar_anim;
    let pill_x = lerp(12.0, 10.0, rail);
    let pill = RectF::new(pill_x, sb.h - 58.0, sb.w - pill_x * 2.0, 46.0);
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
        extra_glow: if hov { 0.28 } else { 0.0 },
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

    let av_r = RectF::new(lerp(22.0, SIDEBAR_RAIL_W * 0.5 - 15.0, rail), pill.y + 8.0, 30.0, 30.0);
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
    let text_a = smoothstep01(1.0 - rail / 0.35);
    if text_a > 0.01 {
        gpu.draw_text(
            &label,
            RectF::new(av_r.right() + 10.0, pill.y, pill.w - 58.0, pill.h),
            13.5,
            600,
            pal.scaled(text_a).text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
    }
    if hov && rail > 0.6 {
        frame.tooltip = Some((pill, label));
    }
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

/// The playbar floating over the page area `stage`.
pub(super) fn playbar_rect(stage: RectF) -> RectF {
    let w = (stage.w - 36.0).min(960.0);
    RectF::new(stage.x + (stage.w - w) * 0.5, stage.bottom() - 86.0, w, 70.0)
}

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
    let cap = playbar_rect(stage);
    let mx = state.mouse_x;
    let my = state.mouse_y;

    // Zero-top-halo elevation shadow + TRUE AM-Light Optical Liquid Glass refracting live content!
    let presence = if state.settings.anim_speed <= 0.01 {
        0.0
    } else {
        state.hover_fade("bar:glass", cap.contains(mx, my))
    };
    gpu.draw_directional_shadow(cap, 22.0, 0.85, pal.is_light, None, 0.90);
    gpu.draw_liquid_glass(GlassParams {
        rect: cap,
        radius: 22.0,
        is_light: pal.is_light,
        tint_rgb: pal.glass_tint_rgb,
        tint_strength: if pal.is_light { 0.46 } else { 0.54 },
        refraction_px: 10.0 + 2.0 * presence,
        dispersion_px: 0.9 + 0.3 * presence,
        accent_rgb: pal.accent_solid_rgb,
        accent_mix: 0.23 + 0.05 * presence,
        extra_glow: 0.025 + 0.055 * presence,
    });
    // Occlude entire playbar capsule so clicks NEVER bleed through to cards behind it!
    frame.push_hit(cap, UiAction::Occlude, false);

    let PlaybarLayout { left_w, vol_w, cx, bar_w, .. } = playbar_layout(cap);
    let (icon_sz, icon_gap, time_w) = (PLAYBAR_ICON, PLAYBAR_ICON_GAP, PLAYBAR_TIME_W);

    // Left: Artwork + Title/Artist (subtle pill background shown ONLY on hover!)
    let left_pill = RectF::new(cap.x + 12.0, cap.y + 9.0, left_w, 52.0);
    let info_w = left_w - 68.0;
    let lit = state.hover_fade("bar:song", left_pill.contains(mx, my));
    if lit > 0.0 {
        gpu.fill_squircle(
            left_pill,
            12.0,
            color_rgba(0xffffff, if pal.is_light { 0.56 } else { 0.09 } * lit),
        );
    }
    let art_r = RectF::new(left_pill.x + 5.0, left_pill.y + 4.0, 44.0, 44.0);
    state.rect_dock_cover = Some(art_r);
    // While the cover flies its place is empty, and fills again as it arrives at the song page.
    let cover_a = state.artwork_flight.as_ref().map_or(1.0, |f| match f.target {
        FlightTarget::DockCover => 0.0,
        FlightTarget::ImmersiveCover => smoothstep01((f.track.sample(Instant::now()) - 0.65) / 0.35),
        _ => 1.0,
    });
    if cover_a > 0.01 {
        draw_song_cover(gpu, state, pal, art_r, 9.0, pal.alpha * cover_a);
    }

    let np = state.snap.now_playing.as_ref();
    let title = np.map(|t| t.title.as_str()).unwrap_or("尚未播放");
    let has_artist = np.is_some_and(|t| !t.artist.trim().is_empty());
    let artist = np
        .map(|t| t.artist.as_str())
        .unwrap_or("點選任一曲目開始播放");
    let artist_r = RectF::new(art_r.right() + 10.0, left_pill.y + 27.0, info_w, 18.0);
    let artist_hov = has_artist && artist_r.contains(mx, my);
    let title_r = RectF::new(art_r.right() + 10.0, left_pill.y + 7.0, info_w, 20.0);
    let swap = text_swap(state);
    gpu.push_clip(RectF::new(title_r.x - 4.0, left_pill.y, info_w + 6.0, left_pill.h));
    swap.draw_old(gpu, state, |s| &s.title, title_r, 13.0, 600, pal.text_primary);
    swap.draw_old(gpu, state, |s| &s.artist, artist_r, 11.5, 400, pal.text_secondary);
    gpu.draw_text(
        title,
        swap.rect(title_r),
        13.0,
        600,
        swap.color(pal.text_primary),
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        artist,
        swap.rect(artist_r),
        11.5,
        if artist_hov { 600 } else { 400 },
        swap.color(if artist_hov { pal.accent_ink } else { pal.text_secondary }),
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.pop_clip();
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
    let play_hover = if state.settings.anim_speed <= 0.01 {
        0.0
    } else {
        state.hover_fade("bar:play", (mx - cx).abs() <= 18.0 && (my - ty).abs() <= 18.0)
    };
    let play_scale = state.play_press_spring.pos * (1.0 + 0.045 * play_hover);
    let trans_btns = [
        (cx - 88.0, 28.0, Icon::Shuffle, 15.0, state.snap.shuffle_mode > 0, UiAction::ToggleShuffle),
        (cx - 46.0, 34.0, Icon::Prev, 20.0, false, UiAction::Prev),
        (
            cx,
            36.0,
            if state.snap.playing { Icon::Pause } else { Icon::Play },
            24.0 * play_scale,
            false,
            UiAction::TogglePlay,
        ),
        (cx + 46.0, 34.0, Icon::Next, 20.0, false, UiAction::Next),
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
        let col = if matches!(ic, Icon::Play | Icon::Pause) {
            let size = 35.0 * play_scale;
            gpu.fill_squircle(
                RectF::new(bx - size * 0.5, ty - size * 0.5, size, size),
                size * 0.5,
                pal.text_primary,
            );
            color_rgba(if pal.is_light { 0xffffff } else { 0x15151b }, pal.alpha)
        } else if lit {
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
    seek_hint(gpu, state, pal, bar_hit, DragTarget::DockSeek);

    // Right: Heart | Lyrics | Queue | Mute | Volume Bar
    let vol_r = RectF::new(cap.right() - 16.0 - vol_w, cap.y + 26.0, vol_w, 18.0);
    state.rect_dock_vol = Some(vol_r);
    let vol_pct = state.snap.volume.clamp(0.0, 1.0) as f32;
    if vol_r.contains(mx, my) || state.drag_target == DragTarget::DockVol {
        gpu.draw_text(
            &format!("{:.0}%", vol_pct * 100.0),
            RectF::new(vol_r.x, vol_r.y - 19.0, vol_r.w, 18.0),
            11.0,
            600,
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            true,
        );
    }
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
