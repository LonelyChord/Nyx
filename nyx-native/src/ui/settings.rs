use crate::pacing;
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
    let cw = w.min(960.0);
    let x0 = x0 + (w - cw) * 0.5;
    let section = state.settings_section;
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
    y += 50.0;
    let tw = (cw / SettingsTab::ALL.len() as f32).min(150.0);
    for (i, (tab, title)) in SettingsTab::ALL.into_iter().enumerate() {
        let b = RectF::new(x0 + tw * i as f32, y, tw - 6.0, 38.0);
        let on = section == tab;
        if on || b.contains(state.mouse_x, state.mouse_y) {
            gpu.fill_squircle(b, 12.0, if on { pal.accent_soft } else { pal.hover_wash });
        }
        let ink = if on { pal.accent_ink } else { pal.text_secondary };
        gpu.draw_text(title, b, 14.0, 600, ink, false, DWRITE_TEXT_ALIGNMENT_CENTER, false);
        frame.push_hit(b, UiAction::SettingsSection(tab), true);
    }
    y += 56.0;
    match section {
        SettingsTab::About => render_about(gpu, state, pal, x0, y, cw, frame),
        SettingsTab::Connections => render_connections(gpu, state, pal, x0, y, cw, frame),
        SettingsTab::Shortcuts => render_shortcuts(gpu, state, pal, x0, y, cw, frame),
        SettingsTab::Services => render_services(gpu, state, pal, x0, y, cw, frame),
        _ => render_preferences(gpu, state, pal, x0, y, cw, frame, section),
    }
}

fn render_about(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    x0: f32,
    y: f32,
    cw: f32,
    frame: &mut UiFrame,
) -> f32 {
    let y = render_update_card(gpu, state, pal, x0, y, cw, frame);
    let card = RectF::new(x0, y, cw, 76.0);
    gpu.fill_squircle(card, 16.0, pal.card_bg);
    gpu.stroke_squircle(card, 16.0, pal.border_subtle, 1.0);
    gpu.draw_text(
        "完全結束 Nyx",
        RectF::new(card.x + 18.0, card.y + 16.0, cw - 160.0, 22.0),
        14.0,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        "停止播放，也不留在系統匣",
        RectF::new(card.x + 18.0, card.y + 39.0, cw - 160.0, 18.0),
        12.0,
        400,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let quit = RectF::new(card.right() - 114.0, card.y + 21.0, 96.0, 34.0);
    let hover = quit.contains(state.mouse_x, state.mouse_y);
    gpu.fill_squircle(quit, 9.0, if hover { pal.hover_wash } else { pal.input_bg });
    gpu.stroke_squircle(quit, 9.0, pal.border_bright, 1.0);
    gpu.draw_text("結束", quit, 12.5, 600, pal.text_primary, false, DWRITE_TEXT_ALIGNMENT_CENTER, false);
    frame.push_hit(quit, UiAction::QuitApp, true);
    card.bottom() + 20.0
}

fn render_update_card(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    x0: f32,
    y: f32,
    cw: f32,
    frame: &mut UiFrame,
) -> f32 {
    // Software Update card (GitHub Releases `native-v*` auto-check & 1-click self-update)
    let is_dl = matches!(state.update_status, UpdateStatus::Downloading(_, _));
    let up_card_h = if is_dl { 114.0f32 } else { 98.0f32 };
    let up_r = RectF::new(x0, y, cw, up_card_h);
    let up_has_new =
        matches!(state.update_status, UpdateStatus::Available(_) | UpdateStatus::Downloading(_, _));
    gpu.fill_squircle(up_r, 16.0, pal.card_bg);
    gpu.stroke_squircle(up_r, 16.0, if up_has_new { pal.accent_ink } else { pal.border_subtle }, 1.0);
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
        UpdateStatus::Checking => {
            ("正在檢查更新…".to_string(), format!("目前版本 v{}", updater::CURRENT_VERSION), false)
        }
        UpdateStatus::UpToDate(_) => {
            ("已是最新版本".to_string(), format!("目前版本 v{}", updater::CURRENT_VERSION), false)
        }
        UpdateStatus::Available(info) => {
            let mb = (info.size_bytes as f64) / (1024.0 * 1024.0);
            (
                format!("發現新版本 v{}", info.version),
                format!("下載約 {mb:.1} MB，完成後會自動重新啟動 Nyx"),
                false,
            )
        }
        UpdateStatus::Downloading(info, frac) => (
            format!("正在下載 v{}… {:.0}%", info.version, (frac * 100.0).clamp(0.0, 100.0)),
            "完成後會自動安裝並重新啟動 Nyx".to_string(),
            false,
        ),
        UpdateStatus::Error(e) => ("無法檢查或下載更新".to_string(), e.clone(), true),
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
            gpu.fill_squircle(RectF::new(bar_r.x, bar_r.y, fw, bar_r.h), 3.0, pal.accent_solid);
        }
        _ => {
            let checking = matches!(state.update_status, UpdateStatus::Checking);
            let b_chk = RectF::new(up_r.right() - 114.0, up_r.y + 46.0, 96.0, 34.0);
            gpu.fill_squircle(b_chk, 9.0, if checking { pal.accent_soft } else { pal.input_bg });
            gpu.stroke_squircle(b_chk, 9.0, if checking { pal.accent_ink } else { pal.border_bright }, 1.0);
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
    y + up_card_h + 18.0
}

/// How the pill of a connection reads: fine, not in use, or something to look at.
#[derive(Clone, Copy, PartialEq)]
enum Health {
    Good,
    Idle,
    Trouble,
}

fn render_connections(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    x: f32,
    y: f32,
    w: f32,
    frame: &mut UiFrame,
) -> f32 {
    use Health::*;
    let spotify_login = spotify_api::is_authorized();
    let apple_login = am_api::is_authorized();
    let (engine, engine_health, paired, paired_health, hint) = match &state.soloist_status {
        SoloistStatus::Ready => {
            ("已連線".to_string(), Good, "已配對", Good, "若手機沒有切換播放裝置，請選擇「Nyx Soloist」。")
        }
        SoloistStatus::WaitingPair => (
            "已連線".to_string(),
            Good,
            "等待配對",
            Trouble,
            "請在同一個 Wi-Fi 下，從 Spotify 的「連接裝置」選擇 Nyx Soloist。",
        ),
        SoloistStatus::Reconnecting(n) => {
            (format!("重連中 {n}/5"), Trouble, "待確認", Idle, "正在自動重試，不用重新登入或輸入金鑰。")
        }
        SoloistStatus::Starting => ("啟動中".to_string(), Idle, "待確認", Idle, "正在等候本機播放引擎回應。"),
        SoloistStatus::Downloading => ("下載中".to_string(), Idle, "待確認", Idle, "下載完成後會自動啟動。"),
        SoloistStatus::Error(e) => ("連線失敗".to_string(), Trouble, "待確認", Idle, e.as_str()),
        _ => ("未啟動".to_string(), Idle, "待確認", Idle, "啟動 Soloist 後就能確認裝置配對。"),
    };
    let (agent, agent_health, apple_hint) = match state.apple_flags {
        (true, _) => ("已連線", Good, "播放服務已連線，可以從曲庫選歌。"),
        (_, true) => ("已中斷", Trouble, "下次播放會重新連線。若仍然失敗，請確認已安裝 Apple Music。"),
        _ => ("待機", Idle, "選歌播放時，Nyx 會啟動本機播放服務。"),
    };
    let login = |ok| if ok { ("已登入", Good) } else { ("未登入", Idle) };
    let (sp_login, sp_login_health) = login(spotify_login);
    let (am_login, am_login_health) = login(apple_login);
    let sp_rows = [
        ("Spotify 帳號", sp_login, sp_login_health),
        ("本機引擎", engine.as_str(), engine_health),
        ("裝置配對", paired, paired_health),
    ];
    let am_rows = [("Apple Music 帳號", am_login, am_login_health), ("播放服務", agent, agent_health)];
    let wide = w >= 710.0;
    let col = if wide { (w - 16.0) * 0.5 } else { w };
    let top = y;
    for (i, (title, rows, note)) in [
        (
            "Spotify",
            sp_rows.as_slice(),
            if spotify_login { hint } else { "請先在「帳號與音質」登入 Spotify。" },
        ),
        (
            "Apple Music",
            am_rows.as_slice(),
            if apple_login { apple_hint } else { "請先在「帳號與音質」登入 Apple Music。" },
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let left = x + if wide { i as f32 * (col + 16.) } else { 0. };
        let ty = top + if wide { 0. } else { i as f32 * 347. };
        let card = RectF::new(left, ty, col, 331.);
        gpu.fill_squircle(card, 18., pal.card_bg);
        gpu.stroke_squircle(card, 18., pal.border_subtle, 1.);
        gpu.draw_text(
            title,
            RectF::new(left + 22., ty + 14., col - 44., 32.),
            17.,
            700,
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        for (j, (name, value, health)) in rows.iter().enumerate() {
            let row = RectF::new(left + 22., ty + 57. + 43. * j as f32, col - 44., 36.);
            gpu.draw_text(
                name,
                row,
                13.,
                500,
                pal.text_secondary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            let ink = match health {
                Good => color_rgba(if pal.is_light { 0x13724b } else { 0x78e4b1 }, pal.alpha),
                Idle => pal.text_secondary,
                Trouble => color_rgba(if pal.is_light { 0x975100 } else { 0xf4bd73 }, pal.alpha),
            };
            let pill = RectF::new(row.right() - 106., row.y + 3., 106., 30.);
            let mut tint = ink;
            tint.a *= 0.10;
            gpu.fill_squircle(pill, 15., tint);
            gpu.draw_text(value, pill, 12.5, 600, ink, false, DWRITE_TEXT_ALIGNMENT_CENTER, false);
        }
        gpu.draw_text(
            note,
            RectF::new(left + 22., ty + 190., col - 44., 69.),
            12.5,
            400,
            pal.text_secondary,
            true,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        let (label, action) = if i == 1 {
            ("帳號與音質", UiAction::SettingsSection(SettingsTab::Services))
        } else if !spotify_login || matches!(state.soloist_status, SoloistStatus::NotConfigured) {
            ("帳號與音質", UiAction::SettingsSection(SettingsTab::Services))
        } else if matches!(state.soloist_status, SoloistStatus::Ready | SoloistStatus::WaitingPair) {
            ("重新檢查", UiAction::SyncSoloist)
        } else if matches!(state.soloist_status, SoloistStatus::Error(_) | SoloistStatus::Stopped) {
            ("啟動 Soloist", UiAction::StartSoloist)
        } else {
            ("停止", UiAction::StopSoloist)
        };
        let button = RectF::new(left + 22., ty + 273., 128., 36.);
        gpu.fill_squircle(
            button,
            11.,
            if button.contains(state.mouse_x, state.mouse_y) { pal.hover_wash } else { pal.accent_soft },
        );
        gpu.draw_text(label, button, 13., 600, pal.accent_ink, false, DWRITE_TEXT_ALIGNMENT_CENTER, false);
        frame.push_hit(button, action, true);
    }
    top + if wide { 347. } else { 694. }
}

fn render_shortcuts(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    x: f32,
    y: f32,
    w: f32,
    frame: &mut UiFrame,
) -> f32 {
    use crate::personal::{current, label, KEYS, VIEW_KEYS};
    let wide = w >= 660.;
    let col = if wide { (w - 16.) * 0.5 } else { w };
    let instruction = if let Some(i) = state.record_key {
        format!("正在設定「{}」：按字母或 Ctrl 加字母，Esc 取消", KEYS[i].0)
    } else {
        "點選按鍵即可修改。輸入文字時，播放快捷鍵會暫停。".into()
    };
    let reset = RectF::new(x + w - 116., y, 116., 34.);
    gpu.draw_text(
        &instruction,
        RectF::new(x + 4., y, w - 130., 36.),
        13.,
        500,
        pal.text_secondary,
        true,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.fill_squircle(
        reset,
        10.,
        if reset.contains(state.mouse_x, state.mouse_y) { pal.hover_wash } else { pal.input_bg },
    );
    gpu.draw_text(
        "還原預設按鍵",
        reset,
        12.5,
        600,
        pal.accent_ink,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(reset, UiAction::ResetKeys, true);
    let groups = [("歌詞與視窗", 0..VIEW_KEYS), ("播放控制", VIEW_KEYS..KEYS.len())];
    for (i, (title, ids)) in groups.into_iter().enumerate() {
        let left = x + if wide { i as f32 * (col + 16.) } else { 0. };
        let top = y + 48. + if wide { 0. } else { i as f32 * 365. };
        let card = RectF::new(left, top, col, 350.);
        gpu.fill_squircle(card, 18., pal.card_bg);
        gpu.stroke_squircle(card, 18., pal.border_subtle, 1.);
        gpu.draw_text(
            title,
            RectF::new(left + 22., top + 14., col - 44., 28.),
            15.,
            700,
            pal.accent_ink,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        for (j, id) in ids.enumerate() {
            let (desc, base) = KEYS[id];
            let key = current(&state.settings.shortcuts, id);
            let editing = state.record_key == Some(id);
            let text = if editing { "請按鍵…".into() } else { label(key) };
            let ty = top + 54. + j as f32 * 47.;
            let pill = RectF::new(left + col - 128., ty, 106., 32.);
            let hot = pill.contains(state.mouse_x, state.mouse_y);
            gpu.draw_text(
                desc,
                RectF::new(left + 22., ty, col - 158., 32.),
                13.5,
                500,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            gpu.fill_squircle(
                pill,
                10.,
                if editing || base != key {
                    pal.accent_soft
                } else if hot {
                    pal.hover_wash
                } else {
                    pal.input_bg
                },
            );
            gpu.stroke_squircle(
                pill,
                10.,
                if editing || hot { pal.accent_ink } else { pal.border_subtle },
                1.,
            );
            gpu.draw_text(
                &text,
                pill,
                12.5,
                600,
                if editing || base != key { pal.accent_ink } else { pal.text_primary },
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(pill, UiAction::RecordKey(id), true);
        }
    }
    let bottom = y + 48. + if wide { 364. } else { 729. };
    gpu.draw_text(
        "固定按鍵     ← →   快轉或倒退五秒      ↑ ↓   音量      Ctrl + A   多選中全選      Esc   返回",
        RectF::new(x + 4., bottom, w - 8., 42.),
        12.,
        400,
        pal.text_muted,
        true,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    bottom + 54.
}

fn render_services(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    x0: f32,
    mut y: f32,
    cw: f32,
    frame: &mut UiFrame,
) -> f32 {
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
                        "請在相同區域網路的 Spotify App 選擇「Nyx Soloist」".to_string(),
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
                        "Soloist 連線失敗".to_string(),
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

    y
}

fn render_colors(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    card: RectF,
    y: f32,
    frame: &mut UiFrame,
) {
    use crate::personal::PRESETS;
    let active = if state.settings.dynamic_accent {
        0
    } else {
        1 + state.settings.accent_preset as usize
    };
    let name = match active {
        0 => "跟隨封面",
        1 => "平台預設",
        i => PRESETS[i - 2].title,
    };
    let x = card.x + 18.;
    gpu.draw_text(
        "主題色",
        RectF::new(x, y, 130., 20.),
        14.,
        600,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    gpu.draw_text(
        name,
        RectF::new(x, y + 21., 120., 18.),
        12.,
        500,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let pitch = ((card.w - 140.) / 8.6).clamp(28., 46.);
    for (i, preset) in PRESETS.iter().enumerate() {
        let cx = card.right() - 18. - pitch * (4.5 - i as f32);
        let dot = RectF::new(cx - 12., y + 7., 24., 24.);
        let hit = RectF::new(cx - pitch * 0.5, y, pitch, 38.);
        gpu.fill_squircle(
            dot,
            12.,
            color_rgba(if pal.is_light { preset.solid } else { preset.ink }, pal.alpha),
        );
        if active == i + 2 || hit.contains(state.mouse_x, state.mouse_y) {
            gpu.stroke_squircle(
                RectF::new(cx - 15., y + 4., 30., 30.),
                15.,
                if active == i + 2 { pal.text_primary } else { pal.text_muted },
                1.6,
            );
        }
        frame.push_hit(hit, UiAction::SetAccent(i as u8 + 2), true);
    }
    for (i, label) in ["隨封面", "預設"].into_iter().enumerate() {
        let b =
            RectF::new(card.right() - 18. - pitch * (8.6 - 1.8 * i as f32), y + 3., pitch * 1.8 - 5., 32.);
        gpu.fill_squircle(
            b,
            9.,
            if i == active {
                pal.accent_soft
            } else if b.contains(state.mouse_x, state.mouse_y) {
                pal.hover_wash
            } else {
                pal.input_bg
            },
        );
        gpu.draw_text(
            label,
            b,
            12.,
            600,
            if i == active { pal.accent_ink } else { pal.text_secondary },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(b, UiAction::SetAccent(i as u8), true);
    }
}

fn render_lyric_choices(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    card: RectF,
    y: f32,
    frame: &mut UiFrame,
) {
    for (i, (name, labels)) in [
        ("歌詞行距", ["緊密", "標準", "寬鬆"]),
        ("翻譯字級", ["較小", "標準", "較大"]),
        ("目前歌詞位置", ["偏上", "預設", "置中"]),
    ]
    .into_iter()
    .enumerate()
    {
        let top = y + 52. * i as f32;
        gpu.draw_text(
            name,
            RectF::new(card.x + 18., top, 148., 34.),
            14.,
            600,
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        let pitch = ((card.w - 180.) / 3.).clamp(60., 84.);
        for (j, label) in labels.into_iter().enumerate() {
            let option = [1, 0, 2][j];
            let on = state.settings.lyric_layout[i] == option;
            let b = RectF::new(
                card.right() - 18. - pitch * (3 - j) as f32 + 4.,
                top,
                pitch - 4.,
                34.,
            );
            gpu.fill_squircle(
                b,
                9.,
                if on {
                    pal.accent_soft
                } else if b.contains(state.mouse_x, state.mouse_y) {
                    pal.hover_wash
                } else {
                    pal.input_bg
                },
            );
            gpu.stroke_squircle(b, 9., if on { pal.accent_ink } else { pal.border_subtle }, 1.);
            gpu.draw_text(
                label,
                b,
                12.5,
                600,
                if on { pal.accent_ink } else { pal.text_secondary },
                false,
                DWRITE_TEXT_ALIGNMENT_CENTER,
                false,
            );
            frame.push_hit(b, UiAction::SetLyricLayout(i, option), true);
        }
    }
}

fn render_frame_rate(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    card: RectF,
    y: f32,
    frame: &mut UiFrame,
) {
    let (left, center) = (DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_CENTER);
    let x = card.x + 18.0;
    gpu.draw_text(
        "畫面更新率",
        RectF::new(x, y, 220.0, 22.0),
        14.0,
        600,
        pal.text_primary,
        false,
        left,
        false,
    );
    let hint = "越高越流暢，也越耗電。不會超過螢幕的更新率";
    gpu.draw_text(hint, RectF::new(x, y + 22.0, 320.0, 18.0), 12.0, 400, pal.text_muted, false, left, false);
    let mut right = card.right() - 18.0;
    for rate in pacing::RATES.into_iter().rev() {
        let (label, w) = match rate {
            pacing::UNLIMITED => ("無限制".to_string(), 64.0),
            rate => (rate.to_string(), 54.0),
        };
        let r = RectF::new(right - w, y + 4.0, w, 32.0);
        let on = state.settings.frame_rate == rate;
        gpu.fill_squircle(r, 9.0, if on { pal.accent_soft } else { pal.input_bg });
        gpu.stroke_squircle(r, 9.0, if on { pal.accent_ink } else { pal.border_subtle }, 1.2);
        let ink = if on { pal.text_primary } else { pal.text_secondary };
        gpu.draw_text(&label, r, 12.0, 600, ink, false, center, false);
        frame.push_hit(r, UiAction::SetFrameRate(rate), true);
        right = r.x - 5.0;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_preferences(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    x0: f32,
    y: f32,
    cw: f32,
    frame: &mut UiFrame,
    section: SettingsTab,
) -> f32 {
    // Appearance & Motion toggles card (Nyx App General Settings)
    let mut toggles = vec![
        ("封面光暈背景", "在背景加上封面顏色的柔和光暈", state.settings.ambient_glow, UiAction::ToggleAmbientGlow),
        ("背景緩慢流動", "播放時光暈會慢慢飄動，暫停時靜止", state.settings.fluid_motion, UiAction::ToggleFluidMotion),
        (
            "桌面歌詞",
            "在其他視窗上方顯示目前的歌詞，可以拖曳移動",
            state.settings.desktop_lyrics,
            UiAction::ToggleDesktopLyrics,
        ),
        (
            "鎖定桌面歌詞",
            "固定位置，滑鼠會直接點到後面的視窗",
            state.settings.desktop_lyrics_locked,
            UiAction::ToggleDesktopLyricsLock,
        ),
        ("清晰歌詞", "播放時保留每一行的清晰度，只用亮度區分目前歌詞", state.settings.crisp_lyrics, UiAction::ToggleCrispLyrics),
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
    toggles.retain(|t| match t.3 {
        UiAction::ToggleDynamicAccent | UiAction::ToggleAmbientGlow | UiAction::ToggleFluidMotion => {
            section == SettingsTab::Appearance
        }
        UiAction::ToggleCloseToTray | UiAction::ToggleAutostart | UiAction::ToggleDiscordRpc => {
            section == SettingsTab::General
        }
        _ => section == SettingsTab::Lyrics,
    });
    let card_h = 36.0
        + (toggles.len() as f32) * 56.0
        + match section {
            SettingsTab::Appearance => 406.0,
            SettingsTab::Lyrics => 196.0,
            _ => 0.0,
        };
    let card_r = RectF::new(x0, y, cw, card_h);
    gpu.fill_squircle(card_r, 16.0, pal.card_bg);
    gpu.stroke_squircle(card_r, 16.0, pal.border_subtle, 1.0);
    let mut ry = card_r.y + 18.0;

    if section == SettingsTab::Appearance {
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
    }
    if section == SettingsTab::Appearance {
        render_frame_rate(gpu, state, pal, card_r, ry, frame);
        ry += 58.0;
        render_colors(gpu, state, pal, card_r, ry, frame);
        ry += 58.;
    }
    if section == SettingsTab::Lyrics {
        render_lyric_choices(gpu, state, pal, card_r, ry, frame);
        ry += 156.;
    }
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

    if section != SettingsTab::Lyrics {
        return y + card_h + 20.0;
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
