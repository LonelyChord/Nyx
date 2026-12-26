use super::*;

pub(super) fn render_settings_view(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    x0: f32,
    mut y: f32,
    w: f32,
    frame: &mut UiFrame,
) -> f32 {
    let cw = w.min(760.0);
    gpu.draw_text(
        "外觀與設定",
        RectF::new(x0, y, cw, 34.0),
        24.0,
        700,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    y += 48.0;

    // Profile card
    let prof_r = RectF::new(x0, y, cw, 108.0);
    gpu.fill_squircle(prof_r, 16.0, pal.card_bg);
    gpu.stroke_squircle(prof_r, 16.0, pal.border_subtle, 1.0);
    gpu.draw_text(
        "名稱與頭像",
        RectF::new(prof_r.x + 18.0, prof_r.y + 14.0, cw - 36.0, 22.0),
        13.5,
        600,
        pal.accent_ink,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let in_w = (cw - 126.0) * 0.5;
    let name_r = RectF::new(prof_r.x + 18.0, prof_r.y + 48.0, in_w, 36.0);
    let av_r = RectF::new(name_r.right() + 10.0, prof_r.y + 48.0, in_w, 36.0);
    let apply_r = RectF::new(av_r.right() + 10.0, prof_r.y + 48.0, 70.0, 36.0);

    for (r, field, val, ph, tag) in [
        (name_r, InputField::DisplayName, &state.display_name_input, "顯示名稱…", "input:name"),
        (av_r, InputField::AvatarUrl, &state.avatar_url_input, "頭像圖片路徑或網址…", "input:avatar"),
    ] {
        let foc = state.focused_input == field;
        gpu.fill_squircle(r, 9.0, pal.input_bg);
        gpu.stroke_squircle(r, 9.0, if foc { pal.accent_ink } else { pal.border_subtle }, if foc { 1.4 } else { 1.0 });
        let text_r = r.inset(10.0, 0.0);
        let sel_id = fnv1a64(tag, 1, 0);
        if foc && state.input_all_selected && !val.is_empty() {
            let mut hl = pal.accent_solid;
            hl.a = if pal.is_light { 0.30 } else { 0.44 };
            gpu.draw_text_selection_highlight(
                val,
                text_r,
                12.5,
                400,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                0,
                val.encode_utf16().count(),
                hl,
            );
        } else if let Some(ref sel) = state.text_selection {
            if sel.id == sel_id && sel.anchor != sel.caret && !val.is_empty() {
                let mut hl = pal.accent_solid;
                hl.a = if pal.is_light { 0.30 } else { 0.44 };
                gpu.draw_text_selection_highlight(
                    val,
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
        let disp = if val.is_empty() {
            if foc { "" } else { ph }
        } else {
            val.as_str()
        };
        gpu.draw_text(
            disp,
            text_r,
            12.5,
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
                12.5,
                400,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                val.encode_utf16().count(),
                pal.accent_ink,
            );
        }
        frame.push_hit(r, UiAction::FocusInput(field), true);
        frame.push_selectable(
            sel_id,
            text_r,
            val,
            12.5,
            400,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            true,
        );
    }
    gpu.fill_squircle(apply_r, 9.0, pal.accent_solid);
    gpu.draw_text(
        "套用",
        apply_r,
        13.0,
        600,
        pal.on_accent,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(apply_r, UiAction::ApplyProfile, true);
    y += 126.0;

    // ---- Expandable Card 1: Apple Music Settings (Account + Apple Music Streaming Quality) ----
    let am_authed = am_api::is_authorized();
    let am_auth = am_api::get_auth_snapshot();
    let am_q_short = match state.settings.audio_quality.as_str() {
        "aac" => "AAC 256k",
        "lossless" => "無損 ALAC",
        "atmos" => "空間音訊",
        _ => "高解析無損",
    };
    let am_open = state.settings_am_expanded;
    let am_header_h = 52.0f32;
    let am_account_h = if !am_authed && state.apple_manual_token_open {
        118.0f32
    } else {
        66.0f32
    };
    let am_quality_h = 68.0f32;
    let am_card_h = if am_open {
        am_header_h + am_account_h + am_quality_h
    } else {
        am_header_h
    };
    let am_r = RectF::new(x0, y, cw, am_card_h);
    gpu.fill_squircle(am_r, 16.0, pal.card_bg);
    gpu.stroke_squircle(
        am_r,
        16.0,
        if am_authed || am_open {
            color_rgba(APPLE_RED, if am_open { 0.42 } else { 0.26 } * pal.alpha)
        } else {
            pal.border_subtle
        },
        1.0,
    );
    // Clickable Accordion Header
    let am_hdr = RectF::new(am_r.x, am_r.y, cw, am_header_h);
    gpu.fill_squircle(
        RectF::new(am_hdr.x + 18.0, am_hdr.y + 22.0, 8.0, 8.0),
        4.0,
        color_rgba(APPLE_RED, pal.alpha),
    );
    gpu.draw_text(
        "Apple Music 設定",
        RectF::new(am_hdr.x + 34.0, am_hdr.y + 14.0, 220.0, 24.0),
        14.0,
        700,
        color_rgba(if pal.is_light { 0xbe123c } else { 0xfda4af }, pal.alpha),
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let am_summary = if am_authed {
        let who_short = if am_auth.user_name.is_empty() {
            "已登入".to_string()
        } else {
            am_auth.user_name.clone()
        };
        format!("{who_short} · {am_q_short}")
    } else {
        format!("未登入 · {am_q_short}")
    };
    gpu.draw_text(
        &am_summary,
        RectF::new(am_hdr.right() - 280.0, am_hdr.y + 15.0, 236.0, 22.0),
        12.0,
        500,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        false,
    );
    gpu.draw_text(
        if am_open { "▾" } else { "▸" },
        RectF::new(am_hdr.right() - 38.0, am_hdr.y + 14.0, 24.0, 24.0),
        14.0,
        600,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(am_hdr, UiAction::ToggleSettingsApple, true);

    if am_open {
        let mut ay = am_r.y + am_header_h;
        gpu.fill_squircle(
            RectF::new(am_r.x + 18.0, ay, cw - 36.0, 1.0),
            0.5,
            pal.border_subtle,
        );
        ay += 12.0;

        if am_authed {
            let sf = am_auth.storefront.to_ascii_uppercase();
            let who = if am_auth.user_name.is_empty() {
                format!("Apple Music（地區：{sf}）")
            } else {
                format!("{}（地區：{sf}）", am_auth.user_name)
            };
            gpu.draw_text(
                &format!("已登入：{who}"),
                RectF::new(am_r.x + 18.0, ay, cw - 270.0, 22.0),
                13.5,
                600,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            gpu.draw_text(
                "歌單與喜愛的歌曲會自動同步",
                RectF::new(am_r.x + 18.0, ay + 22.0, cw - 270.0, 18.0),
                12.0,
                400,
                pal.text_muted,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            let b_out = RectF::new(am_r.right() - 82.0, ay + 4.0, 64.0, 32.0);
            let b_sw = RectF::new(b_out.x - 102.0, ay + 4.0, 94.0, 32.0);
            gpu.fill_squircle(b_sw, 9.0, pal.input_bg);
            gpu.stroke_squircle(b_sw, 9.0, pal.border_bright, 1.0);
            gpu.draw_text(
                if state.apple_auth_in_progress { "登入中…" } else { "切換帳號" },
                b_sw,
                12.5,
                600,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(b_sw, UiAction::StartAppleLogin(true), true);

            gpu.fill_squircle(b_out, 9.0, color_rgba(RED_ERR, 0.16 * pal.alpha));
            gpu.stroke_squircle(b_out, 9.0, color_rgba(RED_ERR, 0.45 * pal.alpha), 1.0);
            gpu.draw_text(
                "登出",
                b_out,
                12.5,
                600,
                color_rgba(RED_ERR, pal.alpha),
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(b_out, UiAction::LogoutApple, true);
        } else {
            gpu.draw_text(
                "尚未登入 Apple Music 帳戶",
                RectF::new(am_r.x + 18.0, ay, cw - 290.0, 22.0),
                13.5,
                600,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            gpu.draw_text(
                "登入後會同步歌單與喜愛的歌曲，並可播放無損音質",
                RectF::new(am_r.x + 18.0, ay + 22.0, cw - 290.0, 18.0),
                12.0,
                400,
                pal.text_muted,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            let b_login = RectF::new(am_r.right() - 146.0, ay + 4.0, 128.0, 32.0);
            let b_man = RectF::new(b_login.x - 94.0, ay + 4.0, 86.0, 32.0);
            gpu.fill_squircle(b_man, 9.0, pal.input_bg);
            gpu.stroke_squircle(b_man, 9.0, pal.border_subtle, 1.0);
            gpu.draw_text(
                "手動 Token",
                b_man,
                12.0,
                600,
                pal.text_secondary,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(b_man, UiAction::ToggleAppleManualToken, true);

            gpu.fill_squircle(b_login, 9.0, color_rgba(APPLE_RED, pal.alpha));
            gpu.draw_text(
                if state.apple_auth_in_progress { "登入視窗開啟中…" } else { "登入 Apple Music" },
                b_login,
                12.5,
                700,
                color_rgba(0xffffff, pal.alpha),
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(b_login, UiAction::StartAppleLogin(false), true);

            if state.apple_manual_token_open {
                let in_r = RectF::new(am_r.x + 18.0, ay + 54.0, cw - 126.0, 36.0);
                let ok_r = RectF::new(in_r.right() + 8.0, ay + 54.0, 82.0, 36.0);
                let foc = state.focused_input == InputField::AppleToken;
                gpu.fill_squircle(in_r, 9.0, pal.input_bg);
                gpu.stroke_squircle(
                    in_r,
                    9.0,
                    if foc { color_rgba(APPLE_RED, pal.alpha) } else { pal.border_subtle },
                    if foc { 1.4 } else { 1.0 },
                );
                let text_r = in_r.inset(10.0, 0.0);
                let val = &state.apple_token_input;
                let sel_id = fnv1a64("input:settings_apple_tok", 1, 0);
                if foc && state.input_all_selected && !val.is_empty() {
                    let hl = color_rgba(APPLE_RED, if pal.is_light { 0.25 } else { 0.42 });
                    gpu.draw_text_selection_highlight(
                        val,
                        text_r,
                        12.5,
                        400,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        0,
                        val.encode_utf16().count(),
                        hl,
                    );
                }
                let disp = if val.is_empty() {
                    if foc { "" } else { "貼上 media-user-token 或 Cookie…" }
                } else {
                    val.as_str()
                };
                gpu.draw_text(
                    disp,
                    text_r,
                    12.5,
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
                        12.5,
                        400,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        val.encode_utf16().count(),
                        color_rgba(APPLE_RED, pal.alpha),
                    );
                }
                frame.push_hit(in_r, UiAction::FocusInput(InputField::AppleToken), true);
                frame.push_selectable(
                    sel_id,
                    text_r,
                    val,
                    12.5,
                    400,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    true,
                );

                gpu.fill_squircle(ok_r, 9.0, color_rgba(APPLE_RED, pal.alpha));
                gpu.draw_text(
                    "驗證",
                    ok_r,
                    12.5,
                    700,
                    color_rgba(0xffffff, pal.alpha),
                    false,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    false,
                );
                frame.push_hit(ok_r, UiAction::SubmitAppleManualToken, true);
            }
        }

        // Apple Music Streaming Quality row
        let aqy = am_r.y + am_header_h + am_account_h;
        gpu.fill_squircle(
            RectF::new(am_r.x + 18.0, aqy, cw - 36.0, 1.0),
            0.5,
            pal.border_subtle,
        );
        let qrow_y = aqy + 13.0;
        gpu.draw_text(
            "Apple Music 串流音質",
            RectF::new(am_r.x + 18.0, qrow_y, 240.0, 20.0),
            13.5,
            600,
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        gpu.draw_text(
            "音質越高，使用的網路流量越多",
            RectF::new(am_r.x + 18.0, qrow_y + 21.0, (cw - 336.0).clamp(120.0, 320.0), 18.0),
            11.8,
            400,
            pal.text_muted,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        let am_q_opts = [
            ("hi-res", "高解析無損", 78.0f32),
            ("lossless", "無損", 52.0f32),
            ("atmos", "空間音訊", 68.0f32),
            ("aac", "高品質 AAC", 78.0f32),
        ];
        let mut aqx = am_r.right() - 18.0;
        for &(qid, lbl, bw) in am_q_opts.iter().rev() {
            aqx -= bw;
            let r = RectF::new(aqx, qrow_y + 4.0, bw, 32.0);
            let active = state.settings.audio_quality == qid;
            gpu.fill_squircle(
                r,
                9.0,
                if active {
                    color_rgba(APPLE_RED, if pal.is_light { 0.16 } else { 0.24 } * pal.alpha)
                } else {
                    pal.input_bg
                },
            );
            gpu.stroke_squircle(
                r,
                9.0,
                if active {
                    color_rgba(APPLE_RED, 0.85 * pal.alpha)
                } else {
                    pal.border_subtle
                },
                1.2,
            );
            gpu.draw_text(
                lbl,
                r,
                12.0,
                600,
                if active { pal.text_primary } else { pal.text_secondary },
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(r, UiAction::SetAudioQuality(qid.to_string()), true);
            aqx -= 6.0;
        }
    }
    y += am_card_h + 14.0;

    // ---- Expandable Card 2: Spotify Settings (Account + Soloist Engine + Spotify Streaming Quality) ----
    let sp_authed = spotify_api::is_authorized();
    let sp_auth = spotify_api::get_auth_snapshot();
    let soloist_has_key = spotify_soloist::has_api_key();
    let show_soloist_input = !soloist_has_key || state.soloist_key_edit_open;
    let sp_q_short = spotify_soloist::quality_short_label(&state.settings.spotify_audio_quality);
    let sp_open = state.settings_sp_expanded;
    let sp_header_h = 52.0f32;
    let sp_body_h = if sp_authed { 132.0f32 } else { 66.0f32 };
    let sp_quality_h = 68.0f32;
    let sp_card_h = if sp_open {
        sp_header_h + sp_body_h + sp_quality_h
    } else {
        sp_header_h
    };
    let sp_r = RectF::new(x0, y, cw, sp_card_h);
    gpu.fill_squircle(sp_r, 16.0, pal.card_bg);
    gpu.stroke_squircle(
        sp_r,
        16.0,
        if sp_authed || sp_open {
            color_rgba(SPOTIFY_GREEN, if sp_open { 0.44 } else { 0.28 } * pal.alpha)
        } else {
            pal.border_subtle
        },
        1.0,
    );
    // Clickable Accordion Header
    let sp_hdr = RectF::new(sp_r.x, sp_r.y, cw, sp_header_h);
    gpu.fill_squircle(
        RectF::new(sp_hdr.x + 18.0, sp_hdr.y + 22.0, 8.0, 8.0),
        4.0,
        color_rgba(SPOTIFY_GREEN, pal.alpha),
    );
    gpu.draw_text(
        "Spotify 設定",
        RectF::new(sp_hdr.x + 34.0, sp_hdr.y + 14.0, 220.0, 24.0),
        14.0,
        700,
        color_rgba(if pal.is_light { 0x0d5c2b } else { 0x6ee7b7 }, pal.alpha),
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let sp_summary = if sp_authed {
        let eng_tag = match &state.soloist_status {
            SoloistStatus::Reconnecting(n) => format!("重新連線中 · {n}/5"),
            SoloistStatus::Error(_) => "Soloist 連線失敗".into(),
            SoloistStatus::Ready => format!("Nyx Soloist · {sp_q_short}"),
            SoloistStatus::WaitingPair => "待配對 Nyx Soloist".to_string(),
            SoloistStatus::Downloading | SoloistStatus::Starting => "Soloist 啟動中…".to_string(),
            _ => format!("已登入 · {sp_q_short}"),
        };
        if !sp_auth.user_name.is_empty() {
            format!("{} · {eng_tag}", sp_auth.user_name)
        } else {
            eng_tag
        }
    } else {
        format!("未登入 · {sp_q_short}")
    };
    gpu.draw_text(
        &sp_summary,
        RectF::new(sp_hdr.right() - 320.0, sp_hdr.y + 15.0, 276.0, 22.0),
        12.0,
        500,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_TRAILING,
        false,
    );
    gpu.draw_text(
        if sp_open { "▾" } else { "▸" },
        RectF::new(sp_hdr.right() - 38.0, sp_hdr.y + 14.0, 24.0, 24.0),
        14.0,
        600,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(sp_hdr, UiAction::ToggleSettingsSpotify, true);

    if sp_open {
        let sy = sp_r.y + sp_header_h;
        gpu.fill_squircle(
            RectF::new(sp_r.x + 18.0, sy, cw - 36.0, 1.0),
            0.5,
            pal.border_subtle,
        );
        if sp_authed {
            let who = if !sp_auth.user_name.is_empty() {
                format!("{} (Premium)", sp_auth.user_name)
            } else if let EmbeddedPlayerStatus::Connected(ref u) = state.sp_engine_status {
                u.clone()
            } else {
                "Spotify 使用者".to_string()
            };
            let (eng_dot, eng_txt) = match &state.sp_engine_status {
                EmbeddedPlayerStatus::Connected(_) => (
                    color_rgba(SPOTIFY_GREEN, pal.alpha),
                    "已連線，可以使用首頁、搜尋與歌單".to_string(),
                ),
                EmbeddedPlayerStatus::Authorizing | EmbeddedPlayerStatus::Connecting => (
                    color_rgba(0xf59e0b, pal.alpha),
                    "正在連線到 Spotify…".to_string(),
                ),
                EmbeddedPlayerStatus::Error(e) => (
                    color_rgba(RED_ERR, pal.alpha),
                    format!("無法連線到 Spotify：{e}"),
                ),
                EmbeddedPlayerStatus::Disconnected => (
                    pal.text_muted,
                    "尚未連線到 Spotify".to_string(),
                ),
            };
            gpu.draw_text(
                &format!("已登入：{who}"),
                RectF::new(sp_r.x + 18.0, sy + 12.0, cw - 120.0, 22.0),
                13.5,
                600,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            gpu.fill_squircle(
                RectF::new(sp_r.x + 18.0, sy + 41.0, 7.0, 7.0),
                3.5,
                eng_dot,
            );
            gpu.draw_text(
                &eng_txt,
                RectF::new(sp_r.x + 31.0, sy + 35.0, cw - 140.0, 20.0),
                11.8,
                400,
                pal.text_muted,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            let b_out = RectF::new(sp_r.right() - 82.0, sy + 16.0, 64.0, 32.0);
            gpu.fill_squircle(b_out, 9.0, color_rgba(RED_ERR, 0.16 * pal.alpha));
            gpu.stroke_squircle(b_out, 9.0, color_rgba(RED_ERR, 0.45 * pal.alpha), 1.0);
            gpu.draw_text(
                "登出",
                b_out,
                12.0,
                600,
                color_rgba(RED_ERR, pal.alpha),
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(b_out, UiAction::LogoutSpotify, true);

            // Divider + Spotify Soloist official lossless engine row
            gpu.fill_squircle(
                RectF::new(sp_r.x + 18.0, sy + 64.0, cw - 36.0, 1.0),
                0.5,
                pal.border_subtle,
            );
            if show_soloist_input {
                gpu.draw_text(
                    "貼上 API Key，用 Spotify 官方的 Soloist 播放無損音質",
                    RectF::new(sp_r.x + 18.0, sy + 72.0, cw - 36.0, 18.0),
                    11.5,
                    600,
                    pal.text_secondary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                let get_w = if cw < 420.0 { 72.0 } else { 86.0 };
                let go_w = if cw < 420.0 { 92.0 } else { 114.0 };
                let key_w = (cw - 36.0 - get_w - go_w - 16.0).max(110.0);
                let key_r = RectF::new(sp_r.x + 18.0, sy + 94.0, key_w, 32.0);
                let get_r = RectF::new(key_r.right() + 8.0, sy + 94.0, get_w, 32.0);
                let go_r = RectF::new(get_r.right() + 8.0, sy + 94.0, go_w, 32.0);

                let foc = state.focused_input == InputField::SpotifyClientId;
                gpu.fill_squircle(key_r, 9.0, pal.input_bg);
                gpu.stroke_squircle(
                    key_r,
                    9.0,
                    if foc { color_rgba(SPOTIFY_GREEN, pal.alpha) } else { pal.border_subtle },
                    if foc { 1.4 } else { 1.0 },
                );
                let text_r = key_r.inset(10.0, 0.0);
                let val = &state.spotify_client_id_input;
                let sel_id = fnv1a64("input:soloist_api_key", 1, 0);
                if foc && state.input_all_selected && !val.is_empty() {
                    let hl = color_rgba(SPOTIFY_GREEN, if pal.is_light { 0.28 } else { 0.42 });
                    gpu.draw_text_selection_highlight(
                        val,
                        text_r,
                        12.0,
                        400,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        0,
                        val.encode_utf16().count(),
                        hl,
                    );
                }
                let masked_key: String;
                let disp = if val.is_empty() {
                    if foc { "" } else { "貼上 Spotify Soloist API Key…" }
                } else if foc {
                    val.as_str()
                } else {
                    let chars: Vec<char> = val.chars().collect();
                    if chars.len() > 6 {
                        let tail: String = chars[chars.len() - 4..].iter().collect();
                        masked_key = format!("••••••••••••{tail}");
                        masked_key.as_str()
                    } else {
                        "••••••••"
                    }
                };
                gpu.draw_text(
                    disp,
                    text_r,
                    12.0,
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
                        12.0,
                        400,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        val.encode_utf16().count(),
                        color_rgba(SPOTIFY_GREEN, pal.alpha),
                    );
                }
                frame.push_hit(key_r, UiAction::FocusInput(InputField::SpotifyClientId), true);
                frame.push_selectable(
                    sel_id,
                    text_r,
                    val,
                    12.0,
                    400,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    true,
                );

                gpu.fill_squircle(get_r, 9.0, pal.input_bg);
                gpu.stroke_squircle(get_r, 9.0, pal.border_subtle, 1.0);
                gpu.draw_text(
                    "取得 Key",
                    get_r,
                    11.8,
                    600,
                    pal.text_secondary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    false,
                );
                frame.push_hit(
                    get_r,
                    UiAction::OpenExternalUrl(spotify_soloist::SOLOIST_DASHBOARD_URL.to_string()),
                    true,
                );

                gpu.fill_squircle(go_r, 9.0, color_rgba(SPOTIFY_GREEN, pal.alpha));
                gpu.draw_text(
                    "啟用無損播放",
                    go_r,
                    12.0,
                    700,
                    color_rgba(0x08170d, pal.alpha),
                    false,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    false,
                );
                frame.push_hit(go_r, UiAction::StartSoloist, true);
            } else {
                let (s_dot, s_title, s_sub, s_running) = match &state.soloist_status {
                    SoloistStatus::Reconnecting(n) => (
                        color_rgba(0xf59e0b, pal.alpha),
                        format!("重新連線中 · {n}/5"),
                        "先嘗試接回原本的播放引擎".to_string(),
                        true,
                    ),
                    SoloistStatus::Ready => (
                        color_rgba(SPOTIFY_GREEN, pal.alpha),
                        format!("「Nyx Soloist」已連線（{sp_q_short}）"),
                        "由 Spotify 官方的 Soloist 播放，最高支援 24-bit/44.1kHz".to_string(),
                        true,
                    ),
                    SoloistStatus::WaitingPair => (
                        color_rgba(0xf59e0b, pal.alpha),
                        "還差一步：配對播放裝置".to_string(),
                        "打開手機或網頁版 Spotify，在裝置列表選擇「Nyx Soloist」".to_string(),
                        true,
                    ),
                    SoloistStatus::Downloading => (
                        color_rgba(0xf59e0b, pal.alpha),
                        "正在下載 Spotify Soloist…".to_string(),
                        "從 Spotify 官方下載，完成後會自動啟動".to_string(),
                        true,
                    ),
                    SoloistStatus::Starting => (
                        color_rgba(0xf59e0b, pal.alpha),
                        "正在啟動 Soloist…".to_string(),
                        "請稍候".to_string(),
                        true,
                    ),
                    SoloistStatus::Error(e) => (
                        color_rgba(RED_ERR, pal.alpha),
                        "Soloist 啟動失敗".to_string(),
                        e.clone(),
                        false,
                    ),
                    SoloistStatus::Stopped | SoloistStatus::NotConfigured => (
                        pal.text_muted,
                        "Soloist 已停止".to_string(),
                        "按「啟動 Soloist」，即可在這台電腦播放".to_string(),
                        false,
                    ),
                };
                gpu.fill_squircle(
                    RectF::new(sp_r.x + 18.0, sy + 85.0, 7.0, 7.0),
                    3.5,
                    s_dot,
                );
                gpu.draw_text(
                    &s_title,
                    RectF::new(sp_r.x + 31.0, sy + 77.0, cw - 240.0, 20.0),
                    12.5,
                    600,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                gpu.draw_text(
                    &s_sub,
                    RectF::new(sp_r.x + 31.0, sy + 101.0, cw - 240.0, 18.0),
                    11.3,
                    400,
                    pal.text_muted,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                let b_act = RectF::new(sp_r.right() - 116.0, sy + 84.0, 98.0, 32.0);
                let b_key = RectF::new(b_act.x - 84.0, sy + 84.0, 76.0, 32.0);
                gpu.fill_squircle(b_key, 9.0, pal.input_bg);
                gpu.stroke_squircle(b_key, 9.0, pal.border_subtle, 1.0);
                gpu.draw_text(
                    "更換 Key",
                    b_key,
                    11.5,
                    600,
                    pal.text_secondary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    false,
                );
                frame.push_hit(b_key, UiAction::ToggleSoloistKeyEdit, true);

                if s_running {
                    gpu.fill_squircle(b_act, 9.0, pal.input_bg);
                    gpu.stroke_squircle(b_act, 9.0, pal.border_bright, 1.0);
                    gpu.draw_text(
                        "停止",
                        b_act,
                        12.0,
                        600,
                        pal.text_primary,
                        false,
                        DWRITE_TEXT_ALIGNMENT_CENTER,
                        false,
                    );
                    frame.push_hit(b_act, UiAction::StopSoloist, true);
                } else {
                    gpu.fill_squircle(b_act, 9.0, color_rgba(SPOTIFY_GREEN, 0.22 * pal.alpha));
                    gpu.stroke_squircle(b_act, 9.0, color_rgba(SPOTIFY_GREEN, 0.65 * pal.alpha), 1.0);
                    gpu.draw_text(
                        "啟動 Soloist",
                        b_act,
                        12.0,
                        700,
                        color_rgba(if pal.is_light { 0x0d5c2b } else { 0x86efac }, pal.alpha),
                        false,
                        DWRITE_TEXT_ALIGNMENT_CENTER,
                        false,
                    );
                    frame.push_hit(b_act, UiAction::StartSoloist, true);
                }
            }
        } else {
            gpu.draw_text(
                "尚未登入 Spotify 帳戶",
                RectF::new(sp_r.x + 18.0, sy + 12.0, cw - 190.0, 22.0),
                13.5,
                600,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            gpu.draw_text(
                "透過瀏覽器登入，需要 Spotify Premium",
                RectF::new(sp_r.x + 18.0, sy + 36.0, cw - 190.0, 18.0),
                12.0,
                400,
                pal.text_muted,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            let go_r = RectF::new(sp_r.right() - 146.0, sy + 16.0, 128.0, 34.0);
            let busy = matches!(
                state.sp_engine_status,
                EmbeddedPlayerStatus::Authorizing | EmbeddedPlayerStatus::Connecting
            );
            gpu.fill_squircle(go_r, 9.0, color_rgba(SPOTIFY_GREEN, pal.alpha));
            gpu.draw_text(
                if busy { "授權連線中…" } else { "登入 Spotify" },
                go_r,
                12.5,
                700,
                color_rgba(0x08170d, pal.alpha),
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(go_r, UiAction::StartSpotifyLogin, true);
        }

        // Spotify Streaming Quality row
        let sqy = sp_r.y + sp_header_h + sp_body_h;
        gpu.fill_squircle(
            RectF::new(sp_r.x + 18.0, sqy, cw - 36.0, 1.0),
            0.5,
            pal.border_subtle,
        );
        let qrow_y = sqy + 13.0;
        gpu.draw_text(
            "Spotify 串流音質",
            RectF::new(sp_r.x + 18.0, qrow_y, 240.0, 20.0),
            13.5,
            600,
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        gpu.draw_text(
            "切換時會重新連線，音樂可能短暫中斷",
            RectF::new(sp_r.x + 18.0, qrow_y + 21.0, 320.0, 18.0),
            11.8,
            400,
            pal.text_muted,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        let sp_q_opts = [
            ("lossless", "無損 24-bit", 80.0f32),
            ("very-high", "極高 320k", 74.0f32),
            ("high", "高 160k", 64.0f32),
            ("normal", "標準 96k", 68.0f32),
        ];
        let mut sqx = sp_r.right() - 18.0;
        for &(qid, lbl, bw) in sp_q_opts.iter().rev() {
            sqx -= bw;
            let r = RectF::new(sqx, qrow_y + 4.0, bw, 32.0);
            let active = state.settings.spotify_audio_quality == qid;
            gpu.fill_squircle(
                r,
                9.0,
                if active {
                    color_rgba(SPOTIFY_GREEN, if pal.is_light { 0.16 } else { 0.22 } * pal.alpha)
                } else {
                    pal.input_bg
                },
            );
            gpu.stroke_squircle(
                r,
                9.0,
                if active {
                    color_rgba(SPOTIFY_GREEN, 0.85 * pal.alpha)
                } else {
                    pal.border_subtle
                },
                1.2,
            );
            gpu.draw_text(
                lbl,
                r,
                12.0,
                600,
                if active { pal.text_primary } else { pal.text_secondary },
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(r, UiAction::SetSpotifyAudioQuality(qid.to_string()), true);
            sqx -= 6.0;
        }
    }
    y += sp_card_h + 18.0;

    // Software Update card (GitHub Releases `native-v*` auto-check & 1-click self-update)
    let is_dl = matches!(state.update_status, UpdateStatus::Downloading(_, _));
    let up_card_h = if is_dl { 114.0f32 } else { 98.0f32 };
    let up_r = RectF::new(x0, y, cw, up_card_h);
    let up_has_new = matches!(
        state.update_status,
        UpdateStatus::Available(_) | UpdateStatus::Downloading(_, _)
    );
    gpu.fill_squircle(up_r, 16.0, pal.card_bg);
    gpu.stroke_squircle(
        up_r,
        16.0,
        if up_has_new { pal.accent_ink } else { pal.border_subtle },
        1.0,
    );
    gpu.draw_text(
        "軟體更新",
        RectF::new(up_r.x + 18.0, up_r.y + 14.0, cw - 36.0, 22.0),
        13.5,
        600,
        pal.accent_ink,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let (up_line1, up_line2, up_is_err) = match &state.update_status {
        UpdateStatus::Idle => (
            "Nyx 會在啟動時自動檢查更新".to_string(),
            format!("目前版本 v{}", updater::CURRENT_VERSION),
            false,
        ),
        UpdateStatus::Checking => (
            "正在檢查更新…".to_string(),
            format!("目前版本 v{}", updater::CURRENT_VERSION),
            false,
        ),
        UpdateStatus::UpToDate(_) => (
            "已是最新版本".to_string(),
            format!("目前版本 v{}", updater::CURRENT_VERSION),
            false,
        ),
        UpdateStatus::Available(info) => {
            let mb = (info.size_bytes as f64) / (1024.0 * 1024.0);
            (
                format!("發現新版本 v{}", info.version),
                format!("下載約 {mb:.1} MB，完成後會自動重新啟動 Nyx"),
                false,
            )
        }
        UpdateStatus::Downloading(info, frac) => (
            format!(
                "正在下載 v{}… {:.0}%",
                info.version,
                (frac * 100.0).clamp(0.0, 100.0)
            ),
            "完成後會自動安裝並重新啟動 Nyx".to_string(),
            false,
        ),
        UpdateStatus::Error(e) => (
            "無法檢查或下載更新".to_string(),
            e.clone(),
            true,
        ),
    };
    gpu.draw_text(
        &up_line1,
        RectF::new(up_r.x + 18.0, up_r.y + 42.0, cw - 290.0, 22.0),
        13.5,
        600,
        if up_is_err { color_rgba(RED_ERR, pal.alpha) } else { pal.text_primary },
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        &up_line2,
        RectF::new(up_r.x + 18.0, up_r.y + 66.0, cw - 290.0, 18.0),
        12.0,
        400,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );

    match &state.update_status {
        UpdateStatus::Available(info) => {
            let b_go = RectF::new(up_r.right() - 108.0, up_r.y + 46.0, 90.0, 34.0);
            let b_log = RectF::new(b_go.x - 86.0, up_r.y + 46.0, 78.0, 34.0);
            let b_chk = RectF::new(b_log.x - 84.0, up_r.y + 46.0, 76.0, 34.0);

            for (r, lbl, act) in [
                (b_chk, "重新檢查", UiAction::CheckForUpdates),
                (b_log, "更新日誌", UiAction::OpenExternalUrl(info.release_url.clone())),
            ] {
                gpu.fill_squircle(r, 9.0, pal.input_bg);
                gpu.stroke_squircle(r, 9.0, pal.border_subtle, 1.0);
                gpu.draw_text(
                    lbl,
                    r,
                    12.0,
                    600,
                    pal.text_secondary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    false,
                );
                frame.push_hit(r, act, true);
            }
            gpu.fill_squircle(b_go, 9.0, pal.accent_solid);
            gpu.draw_text(
                "立即更新",
                b_go,
                12.5,
                700,
                pal.on_accent,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(b_go, UiAction::DownloadAndInstallUpdate, true);
        }
        UpdateStatus::Downloading(_, frac) => {
            let bar_r = RectF::new(up_r.x + 18.0, up_r.bottom() - 16.0, cw - 36.0, 6.0);
            gpu.fill_squircle(bar_r, 3.0, pal.slider_track);
            let fw = (bar_r.w * frac.clamp(0.02, 1.0)).max(6.0);
            gpu.fill_squircle(
                RectF::new(bar_r.x, bar_r.y, fw, bar_r.h),
                3.0,
                pal.accent_solid,
            );
        }
        _ => {
            let checking = matches!(state.update_status, UpdateStatus::Checking);
            let b_chk = RectF::new(up_r.right() - 114.0, up_r.y + 46.0, 96.0, 34.0);
            gpu.fill_squircle(b_chk, 9.0, if checking { pal.accent_soft } else { pal.input_bg });
            gpu.stroke_squircle(
                b_chk,
                9.0,
                if checking { pal.accent_ink } else { pal.border_bright },
                1.0,
            );
            gpu.draw_text(
                if checking { "檢查中…" } else { "檢查更新" },
                b_chk,
                12.5,
                600,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            if !checking {
                frame.push_hit(b_chk, UiAction::CheckForUpdates, true);
            }
        }
    }
    y += up_card_h + 18.0;

    // Appearance & Motion toggles card (Nyx App General Settings)
    let mut toggles = vec![
        ("依封面變換色彩", "介面的重點色會跟著目前歌曲的封面改變", state.settings.dynamic_accent, UiAction::ToggleDynamicAccent),
        ("封面光暈背景", "在背景加上封面顏色的柔和光暈", state.settings.ambient_glow, UiAction::ToggleAmbientGlow),
        ("背景緩慢流動", "播放時光暈會慢慢飄動，暫停時靜止", state.settings.fluid_motion, UiAction::ToggleFluidMotion),
        ("逐字歌詞動畫", "歌詞會隨歌聲逐字亮起", state.settings.karaoke_words, UiAction::ToggleKaraoke),
        ("歌詞中文翻譯", "在外語歌詞下方顯示繁體中文翻譯", state.settings.lyrics_translation, UiAction::ToggleLyricsTranslation),
        ("補齊逐字歌詞", "Apple Music 沒有逐字歌詞時，改用其他來源補上", state.settings.third_party_lyrics, UiAction::ToggleThirdPartyLyrics),
        ("關閉視窗後繼續播放", "視窗會縮到系統匣；要完全結束，請在系統匣圖示按右鍵", state.settings.close_to_tray, UiAction::ToggleCloseToTray),
        ("開機時自動啟動", "登入 Windows 後在系統匣待命，不會跳出視窗", state.autostart, UiAction::ToggleAutostart),
        ("顯示 Discord 狀態", "讓朋友看到你正在聽的歌", state.settings.discord_rpc, UiAction::ToggleDiscordRpc),
    ];
    if pal.flat {
        // There is no glow in this style; the same switch moves its waves.
        toggles.retain(|t| !matches!(t.3, UiAction::ToggleAmbientGlow));
        for t in &mut toggles {
            if matches!(t.3, UiAction::ToggleFluidMotion) {
                t.1 = "播放時歌曲頁的波浪會慢慢流動，暫停時靜止";
            }
        }
    }
    let card_h = 18.0 + 5.0 * 58.0 + (toggles.len() as f32) * 56.0 + 34.0 + 18.0;
    let card_r = RectF::new(x0, y, cw, card_h);
    gpu.fill_squircle(card_r, 16.0, pal.card_bg);
    gpu.stroke_squircle(card_r, 16.0, pal.border_subtle, 1.0);
    let mut ry = card_r.y + 18.0;

    // Style row
    gpu.draw_text(
        "介面風格",
        RectF::new(card_r.x + 18.0, ry, 240.0, 22.0),
        14.0,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        "玻璃是半透明的層次；月相是平面色彩，月亮會隨歌曲進度變圓",
        RectF::new(card_r.x + 18.0, ry + 22.0, 420.0, 18.0),
        12.0,
        400,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    for (i, (lbl, id)) in [("玻璃", "glass"), ("月相", "moon")].into_iter().enumerate() {
        let r = RectF::new(card_r.right() - 166.0 + i as f32 * 78.0, ry + 4.0, 70.0, 32.0);
        let active = pal.flat == (id == "moon");
        gpu.fill_squircle(r, 9.0, if active { pal.accent_soft } else { pal.input_bg });
        gpu.stroke_squircle(r, 9.0, if active { pal.accent_ink } else { pal.border_subtle }, 1.2);
        gpu.draw_text(
            lbl,
            r,
            12.5,
            600,
            if active { pal.text_primary } else { pal.text_secondary },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(r, UiAction::SetStyle(id), true);
    }
    ry += 58.0;

    // Light and dark row
    gpu.draw_text(
        "深淺色",
        RectF::new(card_r.x + 18.0, ry, 240.0, 22.0),
        14.0,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        "固定深色或淺色，或跟著 Windows 的設定切換",
        RectF::new(card_r.x + 18.0, ry + 22.0, 360.0, 18.0),
        12.0,
        400,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let follow = state.settings.follow_system_theme;
    let light = state.settings.light_theme;
    let btn_system = RectF::new(card_r.right() - 256.0, ry + 4.0, 82.0, 32.0);
    let btn_dark = RectF::new(card_r.right() - 166.0, ry + 4.0, 70.0, 32.0);
    let btn_light = RectF::new(card_r.right() - 88.0, ry + 4.0, 70.0, 32.0);
    for (r, lbl, active, action) in [
        (btn_system, "跟隨系統", follow, UiAction::FollowSystemTheme),
        (btn_dark, "深色", !follow && !light, UiAction::SetLightTheme(false)),
        (btn_light, "淺色", !follow && light, UiAction::SetLightTheme(true)),
    ] {
        gpu.fill_squircle(r, 9.0, if active { pal.accent_soft } else { pal.input_bg });
        gpu.stroke_squircle(r, 9.0, if active { pal.accent_ink } else { pal.border_subtle }, 1.2);
        gpu.draw_text(
            lbl,
            r,
            12.5,
            600,
            if active { pal.text_primary } else { pal.text_secondary },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(r, action, true);
    }
    ry += 58.0;

    // CJK Font preset selector
    gpu.draw_text(
        "中文與日文字體",
        RectF::new(card_r.x + 18.0, ry, 220.0, 22.0),
        14.0,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        "介面、歌名與歌詞使用的字體",
        RectF::new(card_r.x + 18.0, ry + 22.0, 340.0, 18.0),
        12.0,
        400,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let cjk_opts = [
        ("noto-sans", "思源黑體", 76.0f32),
        ("zen-maru", "圓體風格", 76.0f32),
        ("noto-serif", "思源宋體", 76.0f32),
        ("system", "系統預設", 76.0f32),
    ];
    let mut fx = card_r.right() - 18.0;
    for &(id, lbl, bw) in cjk_opts.iter().rev() {
        fx -= bw;
        let r = RectF::new(fx, ry + 4.0, bw, 32.0);
        let active = state.settings.font_family == id;
        gpu.fill_squircle(r, 9.0, if active { pal.accent_soft } else { pal.input_bg });
        gpu.stroke_squircle(r, 9.0, if active { pal.accent_ink } else { pal.border_subtle }, 1.2);
        gpu.draw_text(
            lbl,
            r,
            12.0,
            600,
            if active { pal.text_primary } else { pal.text_secondary },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(r, UiAction::SetFontFamily(id.to_string()), true);
        fx -= 6.0;
    }
    ry += 58.0;

    // English / Numeric mixed font selector
    gpu.draw_text(
        "英文與數字字體",
        RectF::new(card_r.x + 18.0, ry, 220.0, 22.0),
        14.0,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        "介面中英文和數字使用的字體",
        RectF::new(card_r.x + 18.0, ry + 22.0, 340.0, 18.0),
        12.0,
        400,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let en_opts = [
        ("plus-jakarta", "Plus Jakarta", 96.0f32),
        ("inter", "Inter", 68.0f32),
        ("follow", "與中文相同", 82.0f32),
    ];
    let mut ex = card_r.right() - 18.0;
    for &(id, lbl, bw) in en_opts.iter().rev() {
        ex -= bw;
        let r = RectF::new(ex, ry + 4.0, bw, 32.0);
        let active = state.settings.english_font == id;
        gpu.fill_squircle(r, 9.0, if active { pal.accent_soft } else { pal.input_bg });
        gpu.stroke_squircle(r, 9.0, if active { pal.accent_ink } else { pal.border_subtle }, 1.2);
        gpu.draw_text(
            lbl,
            r,
            12.0,
            600,
            if active { pal.text_primary } else { pal.text_secondary },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(r, UiAction::SetEnglishFont(id.to_string()), true);
        ex -= 6.0;
    }
    ry += 58.0;

    // Animation speed selector
    gpu.draw_text(
        "動畫速度",
        RectF::new(card_r.x + 18.0, ry, 220.0, 22.0),
        14.0,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        "調整換頁、封面與捲動動畫的快慢",
        RectF::new(card_r.x + 18.0, ry + 22.0, 320.0, 18.0),
        12.0,
        400,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let spd_opts = [
        (0.60f32, "0.6x", 48.0f32),
        (0.85f32, "0.85x", 54.0f32),
        (1.00f32, "1.0x", 48.0f32),
        (1.35f32, "1.35x", 54.0f32),
        (1.75f32, "1.75x", 54.0f32),
        (0.00f32, "關閉", 48.0f32),
    ];
    let mut sx = card_r.right() - 18.0;
    for &(spd, lbl, bw) in spd_opts.iter().rev() {
        sx -= bw;
        let r = RectF::new(sx, ry + 4.0, bw, 32.0);
        let active = (state.settings.anim_speed - spd).abs() < 0.04;
        gpu.fill_squircle(r, 9.0, if active { pal.accent_soft } else { pal.input_bg });
        gpu.stroke_squircle(r, 9.0, if active { pal.accent_ink } else { pal.border_subtle }, 1.2);
        gpu.draw_text(
            lbl,
            r,
            12.0,
            600,
            if active { pal.text_primary } else { pal.text_secondary },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(r, UiAction::SetAnimSpeed(spd), true);
        sx -= 5.0;
    }
    ry += 58.0;

    for (title, desc, on, act) in toggles {
        gpu.draw_text(
            title,
            RectF::new(card_r.x + 18.0, ry, 340.0, 20.0),
            14.0,
            600,
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        gpu.draw_text(
            desc,
            RectF::new(card_r.x + 18.0, ry + 20.0, 440.0, 18.0),
            12.0,
            400,
            pal.text_muted,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        let sw_r = RectF::new(card_r.right() - 62.0, ry + 6.0, 44.0, 24.0);
        gpu.fill_squircle(sw_r, 12.0, if on { pal.accent_solid } else { pal.slider_track });
        let kx = if on { sw_r.right() - 21.0 } else { sw_r.x + 3.0 };
        gpu.fill_squircle(RectF::new(kx, sw_r.y + 3.0, 18.0, 18.0), 9.0, if on { pal.on_accent } else { color_rgba(0xffffff, 1.0) });
        frame.push_hit(sw_r, act, true);
        ry += 56.0;
    }

    // Lyrics font size row
    gpu.draw_text(
        "歌詞字體大小",
        RectF::new(card_r.x + 18.0, ry + 6.0, 200.0, 22.0),
        14.0,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let b_dec = RectF::new(card_r.right() - 126.0, ry + 2.0, 30.0, 28.0);
    let b_inc = RectF::new(card_r.right() - 48.0, ry + 2.0, 30.0, 28.0);
    gpu.fill_squircle(b_dec, 8.0, pal.input_bg);
    gpu.fill_squircle(b_inc, 8.0, pal.input_bg);
    gpu.draw_text("-", b_dec, 15.0, 600, pal.text_primary, false, DWRITE_TEXT_ALIGNMENT_CENTER, false);
    gpu.draw_text("+", b_inc, 15.0, 600, pal.text_primary, false, DWRITE_TEXT_ALIGNMENT_CENTER, false);
    gpu.draw_text(
        &format!("{} px", state.settings.lyrics_size.round() as i32),
        RectF::new(b_dec.right(), ry + 2.0, 48.0, 28.0),
        12.5,
        600,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        true,
    );
    frame.push_hit(b_dec, UiAction::AdjustLyricsSize(-2.0), true);
    frame.push_hit(b_inc, UiAction::AdjustLyricsSize(2.0), true);

    y + card_h + 20.0
}
