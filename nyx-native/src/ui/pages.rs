use super::*;
use super::settings::render_settings_view;

// ---- Main Stage Views (Home / Discover / Search / Albums / Songs / Recent / Detail / Settings) ----

pub(super) fn render_main_stage(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    stage: RectF,
    frame: &mut UiFrame,
) {
    let pad_x = 30.0;
    let content_w = (stage.w - pad_x * 2.0).max(200.0);
    let mut y = stage.y + 26.0 - state.page_scroll.pos;
    if !state.nav_history.is_empty() {
        y += 34.0;
    }

    if state.active_platform == ActivePlatform::AppleMusic
        && !am_api::is_authorized()
        && state.active_view != ActiveView::Settings
    {
        render_apple_login_stage(gpu, state, pal, stage, frame);
        state.page_scroll_max = 0.0;
        return;
    }

    if state.active_platform == ActivePlatform::Spotify
        && !spotify_api::is_authorized()
        && state.active_view != ActiveView::Settings
    {
        render_spotify_login_stage(gpu, state, pal, stage, frame);
        state.page_scroll_max = 0.0;
        return;
    }

    match state.active_view {
        ActiveView::Home => {
            if let Some(ref msg) = state.loading_text {
                gpu.draw_text(
                    msg,
                    RectF::new(stage.x + pad_x, y, content_w, 32.0),
                    15.0,
                    500,
                    pal.text_secondary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                y += 42.0;
            } else if state.active_platform == ActivePlatform::Spotify && state.shelves.is_empty() {
                let cw = content_w.min(560.0);
                let ch = 252.0f32;
                let cx = stage.x + (stage.w - cw) * 0.5;
                let cy = (stage.y + ((stage.h - 110.0 - ch) * 0.44).max(28.0)).max(stage.y + 28.0);
                let cr = RectF::new(cx, cy, cw, ch);
                gpu.fill_squircle(cr, 18.0, pal.card_bg);
                gpu.stroke_squircle(cr, 18.0, color_rgba(SPOTIFY_GREEN, 0.36 * pal.alpha), 1.0);
                gpu.draw_text(
                    "無法載入 Spotify 曲庫",
                    RectF::new(cr.x + 24.0, cr.y + 22.0, cr.w - 48.0, 28.0),
                    19.0,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                let detail_msg = state
                    .spotify_error
                    .as_deref()
                    .unwrap_or("Spotify 原生連線尚未就緒或未回傳曲庫。請點選「重新整理」或重新登入 Spotify 帳戶。");
                gpu.draw_text(
                    detail_msg,
                    RectF::new(cr.x + 24.0, cr.y + 58.0, cr.w - 48.0, 114.0),
                    12.5,
                    400,
                    pal.text_secondary,
                    true,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                let b_retry = RectF::new(cr.x + 24.0, cr.bottom() - 56.0, 112.0, 36.0);
                let b_out = RectF::new(b_retry.right() + 10.0, cr.bottom() - 56.0, 144.0, 36.0);
                gpu.fill_squircle(b_retry, 10.0, color_rgba(SPOTIFY_GREEN, pal.alpha));
                gpu.draw_text(
                    "重新整理",
                    b_retry,
                    12.5,
                    700,
                    color_rgba(0x08170d, pal.alpha),
                    false,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    false,
                );
                frame.push_hit(b_retry, UiAction::RefreshSpotifyHome, true);

                gpu.fill_squircle(b_out, 10.0, pal.input_bg);
                gpu.stroke_squircle(b_out, 10.0, pal.border_bright, 1.0);
                gpu.draw_text(
                    "登出並更換帳戶",
                    b_out,
                    12.5,
                    600,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                    false,
                );
                frame.push_hit(b_out, UiAction::LogoutSpotify, true);
                y = cr.bottom() + 24.0;
            }
            let shelves = state.shelves.clone();
            for (si, shelf) in shelves.iter().enumerate() {
                if y + 40.0 >= stage.y && y <= stage.bottom() {
                    gpu.draw_text(
                        &shelf.title,
                        RectF::new(stage.x + pad_x, y, content_w, 28.0),
                        19.0,
                        700,
                        pal.text_primary,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                }
                y += 36.0;
                y = render_card_grid(
                    gpu,
                    state,
                    pal,
                    &format!("home-{si}"),
                    &shelf.items,
                    stage.x + pad_x,
                    y,
                    content_w,
                    stage,
                    frame,
                );
                y += 22.0;
            }
        }
        ActiveView::Discover => {
            gpu.draw_text(
                "新發現與排行",
                RectF::new(stage.x + pad_x, y, content_w, 34.0),
                24.0,
                700,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            y += 48.0;
            let albums = state.top_albums.clone();
            if !albums.is_empty() {
                gpu.draw_text(
                    "熱門專輯",
                    RectF::new(stage.x + pad_x, y, content_w, 26.0),
                    17.5,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                y += 34.0;
                y = render_card_grid(gpu, state, pal, "disc-al", &albums, stage.x + pad_x, y, content_w, stage, frame);
                y += 22.0;
            }
            let songs = state.top_songs.clone();
            if !songs.is_empty() {
                gpu.draw_text(
                    "熱門單曲",
                    RectF::new(stage.x + pad_x, y, content_w, 26.0),
                    17.5,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                y += 34.0;
                y = render_track_rows(gpu, state, pal, &songs, stage.x + pad_x, y, content_w, stage, frame);
            }
        }
        ActiveView::Search => {
            let heading = if state.search_term_shown.is_empty() {
                "在左側搜尋欄輸入關鍵字後按 Enter".to_string()
            } else {
                format!("「{}」的搜尋結果", state.search_term_shown)
            };
            gpu.draw_text(
                &heading,
                RectF::new(stage.x + pad_x, y, content_w, 34.0),
                22.0,
                700,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            y += 46.0;
            let artists = state.search_artists.clone();
            if !artists.is_empty() {
                gpu.draw_text(
                    "藝人",
                    RectF::new(stage.x + pad_x, y, content_w, 26.0),
                    17.5,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                y += 34.0;
                y = render_artist_cards(gpu, state, pal, &artists, stage.x + pad_x, y, content_w, stage, frame);
                y += 20.0;
            }
            let songs = state.search_songs.clone();
            if !songs.is_empty() {
                gpu.draw_text(
                    "歌曲",
                    RectF::new(stage.x + pad_x, y, content_w, 26.0),
                    17.5,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                y += 34.0;
                y = render_track_rows(gpu, state, pal, &songs, stage.x + pad_x, y, content_w, stage, frame);
                y += 24.0;
            }
            let albums = state.search_albums.clone();
            if !albums.is_empty() {
                gpu.draw_text(
                    "專輯",
                    RectF::new(stage.x + pad_x, y, content_w, 26.0),
                    17.5,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                y += 34.0;
                y = render_card_grid(gpu, state, pal, "srch-al", &albums, stage.x + pad_x, y, content_w, stage, frame);
            }
        }
        ActiveView::Albums => {
            gpu.draw_text(
                "資料庫專輯",
                RectF::new(stage.x + pad_x, y, content_w, 34.0),
                24.0,
                700,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            y += 48.0;
            let albums = state.lib_albums.clone();
            y = render_card_grid(gpu, state, pal, "lib-al", &albums, stage.x + pad_x, y, content_w, stage, frame);
        }
        ActiveView::Songs => {
            gpu.draw_text(
                "資料庫歌曲",
                RectF::new(stage.x + pad_x, y, content_w, 34.0),
                24.0,
                700,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            y += 48.0;
            let songs = state.lib_songs.clone();
            y = render_track_rows(gpu, state, pal, &songs, stage.x + pad_x, y, content_w, stage, frame);
        }
        ActiveView::Recent => {
            gpu.draw_text(
                "最近播放",
                RectF::new(stage.x + pad_x, y, content_w, 34.0),
                24.0,
                700,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            y += 48.0;
            let songs = state.recent_tracks.clone();
            y = render_track_rows(gpu, state, pal, &songs, stage.x + pad_x, y, content_w, stage, frame);
        }
        ActiveView::Detail => {
            if let Some(detail) = state.detail.clone() {
                if !detail.artwork.is_empty() {
                    state.ensure_art_loaded(&detail.artwork);
                }
                let hero_r = RectF::new(stage.x + pad_x, y, 210.0, 210.0);
                state.rect_detail_hero = Some(hero_r);
                let hide_hero = state
                    .artwork_flight
                    .as_ref()
                    .is_some_and(|f| f.target == FlightTarget::DetailHero);
                if !hide_hero {
                    gpu.draw_directional_shadow(hero_r, 16.0, 0.85, pal.is_light, None, pal.alpha);
                    gpu.draw_squircle_artwork(hero_r, 16.0, &detail.artwork, pal.card_bg, pal.alpha);
                }

                let tx = hero_r.right() + 28.0;
                let tw = (stage.right() - pad_x - tx).max(160.0);
                let det_title_r = RectF::new(tx, y + 66.0, tw, 40.0);
                draw_selectable_text(
                    gpu,
                    state,
                    pal,
                    frame,
                    "detail:title",
                    &detail.name,
                    det_title_r,
                    28.0,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                if !detail.subtitle.is_empty() {
                    let sub_r = RectF::new(tx, y + 110.0, tw.min(340.0), 24.0);
                    let sub_hov = stage.contains(state.mouse_x, state.mouse_y) && sub_r.contains(state.mouse_x, state.mouse_y);
                    let is_album_artist = detail.col_type.contains("album");
                    draw_selectable_text(
                        gpu,
                        state,
                        pal,
                        frame,
                        "detail:subtitle",
                        &detail.subtitle,
                        sub_r,
                        15.0,
                        500,
                        if sub_hov && is_album_artist { pal.text_primary } else { pal.accent_ink },
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                    );
                    if is_album_artist {
                        frame.push_hit(
                            sub_r,
                            UiAction::OpenArtist {
                                name: detail.subtitle.clone(),
                                id: None,
                            },
                            true,
                        );
                    }
                }

                // Play & Shuffle buttons
                let btn_play = RectF::new(tx, y + 154.0, 120.0, 38.0);
                let btn_shuf = RectF::new(btn_play.right() + 12.0, y + 154.0, 114.0, 38.0);
                gpu.fill_squircle(btn_play, 19.0, pal.accent_solid);
                gpu.set_brush(color_rgba(0xffffff, 1.0));
                draw_icon(
                    &gpu.dc,
                    &gpu.d2d_factory,
                    &gpu.round_stroke,
                    Icon::Play,
                    btn_play.x + 26.0,
                    btn_play.y + 19.0,
                    14.0,
                    &gpu.brush.clone().into(),
                );
                gpu.draw_text(
                    "立即播放",
                    RectF::new(btn_play.x + 38.0, btn_play.y, 74.0, btn_play.h),
                    13.5,
                    600,
                    color_rgba(0xffffff, 1.0),
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                frame.push_hit(
                    btn_play,
                    if detail.id.is_empty() || detail.col_type.starts_with("library-") {
                        UiAction::PlayTrack {
                            tracks: detail.tracks.clone(),
                            idx: 0,
                            shuffle: false,
                        }
                    } else {
                        UiAction::PlayCollection(detail.col_type.clone(), detail.id.clone())
                    },
                    true,
                );

                gpu.fill_squircle(btn_shuf, 19.0, pal.card_bg);
                gpu.stroke_squircle(btn_shuf, 19.0, pal.border_bright, 1.0);
                gpu.set_brush(pal.text_primary);
                draw_icon(
                    &gpu.dc,
                    &gpu.d2d_factory,
                    &gpu.round_stroke,
                    Icon::Shuffle,
                    btn_shuf.x + 24.0,
                    btn_shuf.y + 19.0,
                    14.0,
                    &gpu.brush.clone().into(),
                );
                gpu.draw_text(
                    "隨機播放",
                    RectF::new(btn_shuf.x + 38.0, btn_shuf.y, 68.0, btn_shuf.h),
                    13.5,
                    600,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                frame.push_hit(
                    btn_shuf,
                    UiAction::PlayTrack {
                        tracks: detail.tracks.clone(),
                        idx: 0,
                        shuffle: true,
                    },
                    true,
                );

                if !detail.col_type.starts_with("library-") && !detail.id.is_empty() {
                    let btn_lib = RectF::new(btn_shuf.right() + 12.0, y + 154.0, 118.0, 38.0);
                    let lib_hov = stage.contains(state.mouse_x, state.mouse_y)
                        && btn_lib.contains(state.mouse_x, state.mouse_y);
                    gpu.fill_squircle(btn_lib, 19.0, if lib_hov { pal.card_hover } else { pal.card_bg });
                    gpu.stroke_squircle(btn_lib, 19.0, pal.border_bright, 1.0);
                    gpu.set_brush(pal.accent_ink);
                    draw_icon(
                        &gpu.dc,
                        &gpu.d2d_factory,
                        &gpu.round_stroke,
                        Icon::Plus,
                        btn_lib.x + 22.0,
                        btn_lib.y + 19.0,
                        14.0,
                        &gpu.brush.clone().into(),
                    );
                    gpu.draw_text(
                        "加入資料庫",
                        RectF::new(btn_lib.x + 34.0, btn_lib.y, 76.0, btn_lib.h),
                        13.0,
                        600,
                        pal.text_primary,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                    frame.push_hit(
                        btn_lib,
                        UiAction::AddToLibrary {
                            col_type: detail.col_type.clone(),
                            id: detail.id.clone(),
                            catalog_id: detail.id.clone(),
                            label: detail.name.clone(),
                        },
                        true,
                    );
                }

                y += 238.0;
                if detail.tracks.is_empty() {
                    gpu.draw_text(
                        "正在載入曲目列表…",
                        RectF::new(stage.x + pad_x, y, content_w, 28.0),
                        14.0,
                        400,
                        pal.text_muted,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                    y += 36.0;
                } else {
                    y = render_track_rows(
                        gpu,
                        state,
                        pal,
                        &detail.tracks,
                        stage.x + pad_x,
                        y,
                        content_w,
                        stage,
                        frame,
                    );
                }
            }
        }
        ActiveView::Artist => {
            if let Some(artist) = state.artist_detail.clone() {
                if !artist.artwork.is_empty() {
                    state.ensure_art_loaded(&artist.artwork);
                }
                let av_sz = 176.0f32;
                let av_r = RectF::new(stage.x + pad_x, y, av_sz, av_sz);
                gpu.draw_directional_shadow(av_r, av_sz * 0.5, 0.85, pal.is_light, None, pal.alpha);
                gpu.draw_squircle_artwork(av_r, av_sz * 0.5, &artist.artwork, pal.card_bg, pal.alpha);
                gpu.stroke_squircle(av_r, av_sz * 0.5, pal.border_bright, 1.2);

                let tx = av_r.right() + 28.0;
                let tw = (stage.right() - pad_x - tx).max(180.0);
                let name_r = RectF::new(tx, y + 26.0, tw, 42.0);
                draw_selectable_text(
                    gpu,
                    state,
                    pal,
                    frame,
                    "artist:name",
                    &artist.name,
                    name_r,
                    30.0,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                );
                if !artist.genres.is_empty() {
                    let g_str = artist.genres.join(" · ");
                    gpu.draw_text(
                        &g_str,
                        RectF::new(tx, y + 72.0, tw, 22.0),
                        13.5,
                        500,
                        pal.accent_ink,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                }
                if !artist.bio.is_empty() {
                    let bio_r = RectF::new(tx, y + 96.0, tw, 36.0);
                    draw_selectable_text(
                        gpu,
                        state,
                        pal,
                        frame,
                        "artist:bio",
                        &artist.bio,
                        bio_r,
                        12.0,
                        400,
                        pal.text_secondary,
                        true,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                    );
                }

                // Play / Shuffle / Artist Radio buttons
                let mut bx = tx;
                let by = y + 138.0;
                if !artist.top_songs.is_empty() {
                    let btn_play = RectF::new(bx, by, 120.0, 38.0);
                    gpu.fill_squircle(btn_play, 19.0, pal.accent_solid);
                    gpu.set_brush(color_rgba(0xffffff, pal.alpha));
                    draw_icon(
                        &gpu.dc,
                        &gpu.d2d_factory,
                        &gpu.round_stroke,
                        Icon::Play,
                        btn_play.x + 26.0,
                        btn_play.y + 19.0,
                        14.0,
                        &gpu.brush.clone().into(),
                    );
                    gpu.draw_text(
                        "立即播放",
                        RectF::new(btn_play.x + 38.0, btn_play.y, 74.0, btn_play.h),
                        13.5,
                        600,
                        color_rgba(0xffffff, pal.alpha),
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                    frame.push_hit(
                        btn_play,
                        UiAction::PlayTrack {
                            tracks: artist.top_songs.clone(),
                            idx: 0,
                            shuffle: false,
                        },
                        true,
                    );
                    bx = btn_play.right() + 10.0;

                    let btn_shuf = RectF::new(bx, by, 114.0, 38.0);
                    gpu.fill_squircle(btn_shuf, 19.0, pal.card_bg);
                    gpu.stroke_squircle(btn_shuf, 19.0, pal.border_bright, 1.0);
                    gpu.set_brush(pal.text_primary);
                    draw_icon(
                        &gpu.dc,
                        &gpu.d2d_factory,
                        &gpu.round_stroke,
                        Icon::Shuffle,
                        btn_shuf.x + 24.0,
                        btn_shuf.y + 19.0,
                        14.0,
                        &gpu.brush.clone().into(),
                    );
                    gpu.draw_text(
                        "隨機播放",
                        RectF::new(btn_shuf.x + 38.0, btn_shuf.y, 68.0, btn_shuf.h),
                        13.5,
                        600,
                        pal.text_primary,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                    frame.push_hit(
                        btn_shuf,
                        UiAction::PlayTrack {
                            tracks: artist.top_songs.clone(),
                            idx: 0,
                            shuffle: true,
                        },
                        true,
                    );
                    bx = btn_shuf.right() + 10.0;
                }
                if !artist.station_id.is_empty() {
                    let btn_st = RectF::new(bx, by, 114.0, 38.0);
                    gpu.fill_squircle(btn_st, 19.0, pal.card_bg);
                    gpu.stroke_squircle(btn_st, 19.0, pal.border_bright, 1.0);
                    gpu.set_brush(pal.accent_ink);
                    draw_icon(
                        &gpu.dc,
                        &gpu.d2d_factory,
                        &gpu.round_stroke,
                        Icon::Radio,
                        btn_st.x + 24.0,
                        btn_st.y + 19.0,
                        14.0,
                        &gpu.brush.clone().into(),
                    );
                    gpu.draw_text(
                        "藝人電台",
                        RectF::new(btn_st.x + 38.0, btn_st.y, 68.0, btn_st.h),
                        13.5,
                        600,
                        pal.text_primary,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                    frame.push_hit(
                        btn_st,
                        UiAction::PlayCollection("stations".to_string(), artist.station_id.clone()),
                        true,
                    );
                }

                y += av_sz + 32.0;

                if artist.top_songs.is_empty() && artist.albums.is_empty() {
                    gpu.draw_text(
                        "正在載入藝人作品…",
                        RectF::new(stage.x + pad_x, y, content_w, 28.0),
                        14.0,
                        400,
                        pal.text_muted,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                    y += 36.0;
                } else {
                    if !artist.top_songs.is_empty() {
                        gpu.draw_text(
                            "熱門歌曲",
                            RectF::new(stage.x + pad_x, y, content_w, 28.0),
                            19.0,
                            700,
                            pal.text_primary,
                            false,
                            DWRITE_TEXT_ALIGNMENT_LEADING,
                            false,
                        );
                        y += 36.0;
                        y = render_track_rows(
                            gpu,
                            state,
                            pal,
                            &artist.top_songs,
                            stage.x + pad_x,
                            y,
                            content_w,
                            stage,
                            frame,
                        );
                        y += 26.0;
                    }
                    if !artist.albums.is_empty() {
                        gpu.draw_text(
                            "專輯",
                            RectF::new(stage.x + pad_x, y, content_w, 28.0),
                            19.0,
                            700,
                            pal.text_primary,
                            false,
                            DWRITE_TEXT_ALIGNMENT_LEADING,
                            false,
                        );
                        y += 36.0;
                        y = render_card_grid(
                            gpu,
                            state,
                            pal,
                            "art-al",
                            &artist.albums,
                            stage.x + pad_x,
                            y,
                            content_w,
                            stage,
                            frame,
                        );
                        y += 22.0;
                    }
                    if !artist.singles.is_empty() {
                        gpu.draw_text(
                            "單曲與 EP",
                            RectF::new(stage.x + pad_x, y, content_w, 28.0),
                            19.0,
                            700,
                            pal.text_primary,
                            false,
                            DWRITE_TEXT_ALIGNMENT_LEADING,
                            false,
                        );
                        y += 36.0;
                        y = render_card_grid(
                            gpu,
                            state,
                            pal,
                            "art-sg",
                            &artist.singles,
                            stage.x + pad_x,
                            y,
                            content_w,
                            stage,
                            frame,
                        );
                    }
                }
            }
        }
        ActiveView::Settings => {
            y = render_settings_view(gpu, state, pal, stage.x + pad_x, y, content_w, frame);
        }
    }

    let content_total_h = (y + state.page_scroll.pos) - stage.y + 118.0;
    state.page_scroll_max = (content_total_h - stage.h).max(0.0);
}

#[allow(clippy::too_many_arguments)]
fn render_card_grid(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    section_id: &str,
    cards: &[CollectionCard],
    x0: f32,
    y0: f32,
    avail_w: f32,
    clip_stage: RectF,
    frame: &mut UiFrame,
) -> f32 {
    let card_w = 176.0f32;
    let card_h = 224.0f32;
    let gap = 18.0f32;
    let cols = ((avail_w + gap) / (card_w + gap)).floor().max(1.0) as usize;
    let mx = state.mouse_x;
    let my = state.mouse_y;

    for (i, card) in cards.iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let cx = x0 + (col as f32) * (card_w + gap);
        let cy = y0 + (row as f32) * (card_h + gap);
        let cr = RectF::new(cx, cy, card_w, card_h);

        // Viewport culling: skip off-screen cards completely!
        if cr.bottom() < clip_stage.y - 40.0 || cr.y > clip_stage.bottom() + 40.0 {
            continue;
        }

        let hov = clip_stage.contains(mx, my) && cr.contains(mx, my);
        gpu.fill_squircle(cr, 15.0, if hov { pal.card_hover } else { pal.card_bg });
        gpu.stroke_squircle(
            cr,
            15.0,
            if hov { pal.border_bright } else { pal.border_subtle },
            1.0,
        );

        let art_r = RectF::new(cx + 11.0, cy + 11.0, 154.0, 154.0);
        let card_key = format!("{section_id}:{i}");
        state.card_rects.insert(card_key.clone(), art_r);
        if !card.artwork.is_empty() {
            state.ensure_art_loaded(&card.artwork);
        }

        // Pure-D2D downward-offset soft elevation shadow (zero D2D<->D3D11 flush per card!) + Squircle cover
        let hide_card_art = state
            .artwork_flight
            .as_ref()
            .is_some_and(|f| matches!(&f.target, FlightTarget::Card(k) if k == &card_key));
        if !hide_card_art {
            let sh_a = (if pal.is_light {
                if hov { 0.16 } else { 0.10 }
            } else if hov {
                0.42
            } else {
                0.28
            }) * pal.alpha;
            gpu.fill_squircle(
                RectF::new(art_r.x + 2.0, art_r.y + 6.0, art_r.w - 4.0, art_r.h - 2.0),
                10.0,
                color_rgba(0x000000, sh_a),
            );
            gpu.draw_squircle_artwork(art_r, 10.0, &card.artwork, pal.card_hover, pal.alpha);
        }

        // Station `((o)) 電台` badge
        let is_station = card.col_type == "stations" || card.id.starts_with("ra.");
        if is_station {
            let br = RectF::new(art_r.x + 8.0, art_r.y + 8.0, 52.0, 20.0);
            gpu.fill_squircle(br, 10.0, color_rgba(0x10121a, 0.78));
            gpu.stroke_squircle(br, 10.0, color_rgba(0xffffff, 0.18), 0.75);
            gpu.set_brush(color_rgba(0xffffff, 1.0));
            draw_icon(
                &gpu.dc,
                &gpu.d2d_factory,
                &gpu.round_stroke,
                Icon::Radio,
                br.x + 12.0,
                br.y + 10.0,
                11.0,
                &gpu.brush.clone().into(),
            );
            gpu.draw_text(
                "電台",
                RectF::new(br.x + 21.0, br.y, 28.0, br.h),
                10.5,
                600,
                color_rgba(0xffffff, 1.0),
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
        }

        // Card click: Stations start playing immediately; Playlists/Albums open Detail with Continuity FLIP!
        let card_act = if is_station {
            UiAction::PlayCollection("stations".to_string(), card.id.clone())
        } else {
            UiAction::OpenCollection(card.clone(), Some(card_key))
        };
        frame.push_hit(cr, card_act, true);
        if hov {
            let pb = RectF::new(art_r.right() - 46.0, art_r.bottom() - 46.0, 38.0, 38.0);
            gpu.fill_squircle(pb, 19.0, pal.accent_solid);
            gpu.set_brush(color_rgba(0xffffff, 1.0));
            draw_icon(
                &gpu.dc,
                &gpu.d2d_factory,
                &gpu.round_stroke,
                Icon::Play,
                pb.x + 20.0,
                pb.y + 19.0,
                15.0,
                &gpu.brush.clone().into(),
            );
            frame.push_hit(
                pb,
                UiAction::PlayCollection(card.col_type.clone(), card.id.clone()),
                true,
            );
        }

        // Card Title & Subtitle
        let sub = if card.subtitle.trim().is_empty() && is_station {
            "Apple Music 電台"
        } else {
            card.subtitle.as_str()
        };
        gpu.draw_text(
            &card.name,
            RectF::new(cx + 11.0, art_r.bottom() + 8.0, 154.0, 20.0),
            13.5,
            600,
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        gpu.draw_text(
            sub,
            RectF::new(cx + 11.0, art_r.bottom() + 28.0, 154.0, 18.0),
            11.5,
            400,
            pal.text_secondary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
    }

    let rows = (cards.len() + cols - 1) / cols;
    y0 + (rows as f32) * (card_h + gap)
}

#[allow(clippy::too_many_arguments)]
fn render_artist_cards(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    artists: &[CollectionCard],
    x0: f32,
    y0: f32,
    avail_w: f32,
    clip_stage: RectF,
    frame: &mut UiFrame,
) -> f32 {
    let card_w = 160.0f32;
    let card_h = 200.0f32;
    let gap = 18.0f32;
    let cols = ((avail_w + gap) / (card_w + gap)).floor().max(1.0) as usize;
    let mx = state.mouse_x;
    let my = state.mouse_y;

    for (i, card) in artists.iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let cx = x0 + (col as f32) * (card_w + gap);
        let cy = y0 + (row as f32) * (card_h + gap);
        let cr = RectF::new(cx, cy, card_w, card_h);
        if cr.bottom() < clip_stage.y - 40.0 || cr.y > clip_stage.bottom() + 40.0 {
            continue;
        }
        let hov = clip_stage.contains(mx, my) && cr.contains(mx, my);
        gpu.fill_squircle(cr, 15.0, if hov { pal.card_hover } else { pal.card_bg });
        gpu.stroke_squircle(
            cr,
            15.0,
            if hov { pal.border_bright } else { pal.border_subtle },
            1.0,
        );
        if !card.artwork.is_empty() {
            state.ensure_art_loaded(&card.artwork);
        }
        let av_sz = 122.0f32;
        let av_r = RectF::new(cx + (card_w - av_sz) * 0.5, cy + 14.0, av_sz, av_sz);
        gpu.draw_squircle_artwork(av_r, av_sz * 0.5, &card.artwork, pal.card_hover, pal.alpha);
        gpu.stroke_squircle(av_r, av_sz * 0.5, pal.border_subtle, 1.0);
        gpu.draw_text(
            &card.name,
            RectF::new(cx + 10.0, av_r.bottom() + 12.0, card_w - 20.0, 22.0),
            13.5,
            600,
            if hov { pal.accent_ink } else { pal.text_primary },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        gpu.draw_text(
            "藝人",
            RectF::new(cx + 10.0, av_r.bottom() + 34.0, card_w - 20.0, 18.0),
            11.5,
            400,
            pal.text_muted,
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(
            cr,
            UiAction::OpenArtist {
                name: card.name.clone(),
                id: if card.id.is_empty() { None } else { Some(card.id.clone()) },
            },
            true,
        );
    }

    let rows = (artists.len() + cols - 1) / cols;
    y0 + (rows as f32) * (card_h + gap)
}

#[allow(clippy::too_many_arguments)]
fn render_track_rows(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    tracks: &[AgentTrack],
    x0: f32,
    y0: f32,
    w: f32,
    clip_stage: RectF,
    frame: &mut UiFrame,
) -> f32 {
    let row_h = 54.0f32;
    let gap = 4.0f32;
    let pitch = row_h + gap;
    let mx = state.mouse_x;
    let my = state.mouse_y;
    let active_id = state
        .snap
        .now_playing
        .as_ref()
        .map(|t| t.effective_id().to_string())
        .unwrap_or_default();

    for (idx, tr) in tracks.iter().enumerate() {
        let ry = y0 + (idx as f32) * pitch;
        let rr = RectF::new(x0, ry, w, row_h);
        // Zero-cost O(1) viewport culling
        if rr.bottom() < clip_stage.y - 40.0 || rr.y > clip_stage.bottom() + 40.0 {
            continue;
        }
        let is_now = !active_id.is_empty() && tr.effective_id() == active_id;
        let hov = clip_stage.contains(mx, my) && rr.contains(mx, my);
        if is_now {
            gpu.fill_squircle(rr, 11.0, pal.accent_soft);
        } else if hov {
            gpu.fill_squircle(rr, 11.0, pal.hover_wash);
        }

        let art_url = if !tr.artwork_small.is_empty() {
            tr.artwork_small.as_str()
        } else {
            tr.artwork.as_str()
        };
        if !art_url.is_empty() {
            state.ensure_art_loaded(art_url);
        }
        let art_r = RectF::new(rr.x + 12.0, rr.y + 7.0, 40.0, 40.0);
        gpu.draw_squircle_artwork(art_r, 7.0, art_url, pal.card_bg, pal.alpha);

        let title_x = art_r.right() + 12.0;
        let dur_w = 48.0f32;
        let acts_w = 64.0f32;
        let album_w = 196.0f32.min((w * 0.24).max(0.0));
        let title_w = (w - (title_x - rr.x) - album_w - acts_w - dur_w - 30.0).max(80.0);

        let title_r = RectF::new(title_x, rr.y + 8.0, title_w, 20.0);
        let artist_w = if !tr.artist.trim().is_empty() {
            gpu.get_text_layout(
                &tr.artist,
                title_w,
                18.0,
                12.0,
                400,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            )
            .and_then(|l| {
                let mut m = windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS::default();
                unsafe { l.GetMetrics(&mut m).ok().map(|_| m) }
            })
            .map(|m| (m.widthIncludingTrailingWhitespace + 6.0).clamp(32.0, title_w))
            .unwrap_or_else(|| title_w.min(220.0))
        } else {
            0.0
        };
        let artist_r = RectF::new(title_x, rr.y + 28.0, artist_w, 18.0);
        let artist_hov = artist_w > 0.0
            && clip_stage.contains(mx, my)
            && artist_r.contains(mx, my);
        let tr_id_key = tr.effective_id();
        draw_selectable_text(
            gpu,
            state,
            pal,
            frame,
            &format!("tr:{idx}:{tr_id_key}:t"),
            &tr.title,
            title_r,
            13.5,
            600,
            if is_now { pal.accent_ink } else { pal.text_primary },
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
        );
        if artist_w > 0.0 {
            draw_selectable_text(
                gpu,
                state,
                pal,
                frame,
                &format!("tr:{idx}:{tr_id_key}:a"),
                &tr.artist,
                artist_r,
                12.0,
                if artist_hov { 600 } else { 400 },
                if artist_hov { pal.accent_ink } else { pal.text_secondary },
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
            );
        }
        if album_w > 60.0 {
            gpu.draw_text(
                &tr.album,
                RectF::new(rr.right() - dur_w - acts_w - album_w - 22.0, rr.y, album_w, row_h),
                12.0,
                400,
                pal.text_muted,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
        }
        gpu.draw_text(
            &format_ms(tr.duration_ms),
            RectF::new(rr.right() - dur_w - 12.0, rr.y, dur_w, row_h),
            12.0,
            400,
            pal.text_muted,
            false,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            true,
        );

        frame.push_hit(
            rr,
            UiAction::PlayTrack {
                tracks: tracks.to_vec(),
                idx,
                shuffle: false,
            },
            true,
        );
        frame.push_context_track(rr, tr.clone());
        if !tr.artist.trim().is_empty() {
            frame.push_hit(
                artist_r,
                UiAction::OpenArtist {
                    name: tr.artist.clone(),
                    id: None,
                },
                true,
            );
        }

        // Hover quick actions: Love (heart) & More ('•••' add to playlist / library / queue)
        let tr_loved = state.is_track_loved(tr);
        let more_r = RectF::new(rr.right() - dur_w - 42.0, rr.y + 13.0, 28.0, 28.0);
        let love_r = RectF::new(more_r.x - 32.0, rr.y + 13.0, 28.0, 28.0);
        if hov || tr_loved {
            let l_hov = clip_stage.contains(mx, my) && love_r.contains(mx, my);
            if l_hov {
                gpu.fill_squircle(love_r, 14.0, pal.hover_wash);
            }
            gpu.set_brush(if tr_loved {
                color_rgba(HEART_PINK, pal.alpha)
            } else if l_hov {
                pal.text_primary
            } else {
                pal.text_secondary
            });
            draw_icon(
                &gpu.dc,
                &gpu.d2d_factory,
                &gpu.round_stroke,
                if tr_loved { Icon::HeartFilled } else { Icon::Heart },
                love_r.x + 14.0,
                love_r.y + 14.0,
                14.5,
                &gpu.brush.clone().into(),
            );
            frame.push_hit(love_r, UiAction::ToggleLoveTrack(tr.clone()), true);
        }
        if hov {
            let m_hov = clip_stage.contains(mx, my) && more_r.contains(mx, my);
            if m_hov {
                gpu.fill_squircle(more_r, 14.0, pal.hover_wash);
            }
            gpu.set_brush(if m_hov { pal.text_primary } else { pal.text_secondary });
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
            frame.push_hit(
                more_r,
                UiAction::OpenTrackMenu(tr.clone(), more_r.right(), more_r.bottom() + 4.0),
                true,
            );
        }
    }

    y0 + (tracks.len() as f32) * pitch
}

fn render_apple_login_stage(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    stage: RectF,
    frame: &mut UiFrame,
) {
    let cw = (stage.w - 64.0).clamp(360.0, 540.0);
    let ch = if state.apple_manual_token_open { 386.0 } else { 312.0 };
    let cx = stage.x + (stage.w - cw) * 0.5;
    let cy = (stage.y + ((stage.h - 110.0 - ch) * 0.45).max(26.0)).max(stage.y + 24.0);
    let card = RectF::new(cx, cy, cw, ch);

    gpu.draw_directional_shadow(card, 20.0, 0.90, pal.is_light, Some([0.98, 0.18, 0.28]), pal.alpha);
    gpu.fill_squircle(card, 20.0, pal.card_bg);
    gpu.stroke_squircle(
        card,
        20.0,
        color_rgba(APPLE_RED, if pal.is_light { 0.30 } else { 0.38 } * pal.alpha),
        1.2,
    );

    let px = card.x + 28.0;
    let pw = card.w - 56.0;
    let mut y = card.y + 26.0;

    // Apple Red badge pill
    let badge = RectF::new(px, y, 226.0, 24.0);
    gpu.fill_squircle(
        badge,
        12.0,
        color_rgba(APPLE_RED, if pal.is_light { 0.13 } else { 0.22 } * pal.alpha),
    );
    gpu.fill_squircle(
        RectF::new(badge.x + 10.0, badge.y + 8.5, 7.0, 7.0),
        3.5,
        color_rgba(APPLE_RED, pal.alpha),
    );
    gpu.draw_text(
        "Apple Music · 按需登入（0 常駐）",
        RectF::new(badge.x + 22.0, badge.y, badge.w - 28.0, badge.h),
        11.0,
        600,
        color_rgba(if pal.is_light { 0xbe123c } else { 0xfda4af }, pal.alpha),
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    y += 38.0;

    // Title & Description
    gpu.draw_text(
        "登入你的 Apple Music 帳戶",
        RectF::new(px, y, pw, 30.0),
        22.0,
        700,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    y += 36.0;
    gpu.draw_text(
        "點擊下方按鈕開啟一次性官方登入視窗；登入完成後 Nyx 會自動擷取憑證、偵測地區並立即銷毀視窗，平時維持 0 WebView2 與原生無損播放。",
        RectF::new(px, y, pw, 44.0),
        12.5,
        400,
        pal.text_secondary,
        true,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    y += 58.0;

    // Primary CTA: Ephemeral WebView2 Login Window
    let cta_r = RectF::new(px, y, pw, 44.0);
    let cta_hov = cta_r.contains(state.mouse_x, state.mouse_y);
    let cta_bg = if state.apple_auth_in_progress {
        color_rgba(APPLE_RED, 0.55 * pal.alpha)
    } else if cta_hov {
        color_rgba(0xff425c, pal.alpha)
    } else {
        color_rgba(APPLE_RED, pal.alpha)
    };
    gpu.fill_squircle(cta_r, 12.0, cta_bg);
    gpu.draw_text(
        if state.apple_auth_in_progress {
            "等待官方登入視窗完成授權…"
        } else {
            "透過官方視窗登入 Apple Music"
        },
        cta_r,
        14.0,
        700,
        color_rgba(0xffffff, pal.alpha),
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(cta_r, UiAction::StartAppleLogin(false), true);
    y += 58.0;

    // Collapsible Manual Token Fallback Toggle
    let tog_r = RectF::new(px, y, pw, 26.0);
    let tog_hov = tog_r.contains(state.mouse_x, state.mouse_y);
    gpu.draw_text(
        if state.apple_manual_token_open {
            "▾ 進階：手動貼上 media-user-token"
        } else {
            "▸ 進階：手動貼上 media-user-token（免 WebView2 備用）"
        },
        tog_r,
        12.0,
        600,
        if tog_hov { pal.text_primary } else { pal.text_muted },
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(tog_r, UiAction::ToggleAppleManualToken, true);
    y += 32.0;

    if state.apple_manual_token_open {
        let in_r = RectF::new(px, y, pw - 96.0, 38.0);
        let ok_r = RectF::new(in_r.right() + 8.0, y, 88.0, 38.0);
        let foc = state.focused_input == InputField::AppleToken;
        gpu.fill_squircle(in_r, 10.0, pal.input_bg);
        gpu.stroke_squircle(
            in_r,
            10.0,
            if foc { color_rgba(APPLE_RED, pal.alpha) } else { pal.border_bright },
            if foc { 1.5 } else { 1.0 },
        );
        let text_r = in_r.inset(12.0, 0.0);
        let val = &state.apple_token_input;
        let sel_id = fnv1a64("input:apple_tok_stage", 1, 0);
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

        gpu.fill_squircle(ok_r, 10.0, color_rgba(APPLE_RED, pal.alpha));
        gpu.draw_text(
            "驗證登入",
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

fn render_spotify_login_stage(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    stage: RectF,
    frame: &mut UiFrame,
) {
    let cw = (stage.w - 64.0).clamp(360.0, 520.0);
    let ch = 264.0f32;
    let cx = stage.x + (stage.w - cw) * 0.5;
    let cy = (stage.y + ((stage.h - 110.0 - ch) * 0.45).max(26.0)).max(stage.y + 24.0);
    let card = RectF::new(cx, cy, cw, ch);

    gpu.draw_directional_shadow(card, 20.0, 0.90, pal.is_light, Some([0.11, 0.72, 0.33]), pal.alpha);
    gpu.fill_squircle(card, 20.0, pal.card_bg);
    gpu.stroke_squircle(
        card,
        20.0,
        color_rgba(SPOTIFY_GREEN, if pal.is_light { 0.32 } else { 0.38 } * pal.alpha),
        1.2,
    );

    let px = card.x + 28.0;
    let pw = card.w - 56.0;
    let mut y = card.y + 26.0;

    // Emerald badge pill
    let badge = RectF::new(px, y, 224.0, 24.0);
    gpu.fill_squircle(
        badge,
        12.0,
        color_rgba(SPOTIFY_GREEN, if pal.is_light { 0.14 } else { 0.22 } * pal.alpha),
    );
    gpu.fill_squircle(
        RectF::new(badge.x + 10.0, badge.y + 8.5, 7.0, 7.0),
        3.5,
        color_rgba(SPOTIFY_GREEN, pal.alpha),
    );
    gpu.draw_text(
        "Spotify 原生引擎 · librespot 320k",
        RectF::new(badge.x + 22.0, badge.y, badge.w - 28.0, badge.h),
        11.0,
        600,
        color_rgba(if pal.is_light { 0x0d5c2b } else { 0x86efac }, pal.alpha),
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    y += 38.0;

    // Title & Subtitle
    gpu.draw_text(
        "登入你的 Spotify 帳戶",
        RectF::new(px, y, pw, 30.0),
        22.0,
        700,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    y += 34.0;
    gpu.draw_text(
        "免開發者設定、免 Client ID，一鍵透過瀏覽器完成一次性授權，即可與 Apple Music 0ms 雙平台切換並直接在 Nyx 內建播放 320kbps 音訊。",
        RectF::new(px, y, pw, 42.0),
        12.5,
        400,
        pal.text_secondary,
        true,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    y += 56.0;

    // Single-click Login CTA Button
    let busy = matches!(
        state.sp_engine_status,
        EmbeddedPlayerStatus::Authorizing | EmbeddedPlayerStatus::Connecting
    );
    let cta_r = RectF::new(px, y, pw, 44.0);
    let cta_hov = cta_r.contains(state.mouse_x, state.mouse_y);
    let cta_bg = if busy {
        color_rgba(SPOTIFY_GREEN, 0.55 * pal.alpha)
    } else if cta_hov {
        color_rgba(0x1ed760, pal.alpha)
    } else {
        color_rgba(SPOTIFY_GREEN, pal.alpha)
    };
    gpu.fill_squircle(cta_r, 12.0, cta_bg);
    let cta_lbl = match state.sp_engine_status {
        EmbeddedPlayerStatus::Authorizing => "等待瀏覽器完成 Spotify 授權…",
        EmbeddedPlayerStatus::Connecting => "正在連線至 Spotify 串流伺服器…",
        _ => "透過瀏覽器登入 Spotify",
    };
    gpu.draw_text(
        cta_lbl,
        cta_r,
        14.0,
        700,
        color_rgba(0x08170d, pal.alpha),
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
    frame.push_hit(cta_r, UiAction::StartSpotifyLogin, true);
    y += 54.0;

    gpu.draw_text(
        "支援 Spotify Premium 會員；憑證安全保存於本機，之後啟動將自動靜默連線。",
        RectF::new(px, y, pw, 20.0),
        11.0,
        400,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
}
