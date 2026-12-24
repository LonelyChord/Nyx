use super::*;
use super::moon::render_mosaic;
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
                    .unwrap_or("可能是連線還沒完成。請按「重新整理」，或重新登入 Spotify。");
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
                let mut items = &shelf.items[..];
                if pal.flat && si == 0 {
                    let (used, bottom) =
                        render_mosaic(gpu, state, pal, items, stage.x + pad_x, y, content_w, stage, frame);
                    items = &items[used..];
                    y = bottom;
                    if items.is_empty() {
                        y += 22.0;
                        continue;
                    }
                }
                y = render_card_grid(
                    gpu,
                    state,
                    pal,
                    &format!("home-{si}"),
                    items,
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
            let (page_label, albums_label, songs_label) = discover_labels(state.active_platform);
            gpu.draw_text(
                page_label,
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
                    albums_label,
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
            let songs = Arc::new(state.top_songs.clone());
            if !songs.is_empty() {
                gpu.draw_text(
                    songs_label,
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
            let term = state.search_term_shown.as_str();
            let no_results = state.search_songs.is_empty()
                && state.search_artists.is_empty()
                && state.search_albums.is_empty()
                && state.search_playlists.is_empty();
            let (heading, hint) = match state.search_status {
                SearchStatus::Loading => (format!("正在搜尋「{term}」…"), ""),
                SearchStatus::Failed => (format!("無法搜尋「{term}」"), "請檢查網路連線，稍後再試一次"),
                SearchStatus::Done if no_results => {
                    (format!("找不到「{term}」"), "試試其他關鍵字，或縮短搜尋內容")
                }
                SearchStatus::Done => (format!("「{term}」的搜尋結果"), ""),
            };
            gpu.draw_text(
                "搜尋",
                RectF::new(stage.x + pad_x, y, content_w, 34.0),
                24.0,
                700,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            y += 48.0;
            render_search_field(
                gpu,
                state,
                pal,
                SearchField {
                    rect: RectF::new(stage.x + pad_x, y, content_w.min(620.0), 46.0),
                    clip: stage,
                    input: InputField::Search,
                    id: "input:search_page",
                    placeholder: "輸入歌名、藝人或專輯，按 Enter 搜尋",
                    text_size: 15.0,
                    passive: false,
                    on_clear: Some(UiAction::ClearSearch),
                },
                frame,
            );
            y += 46.0 + 26.0;
            if !state.search_term_shown.is_empty() {
                gpu.draw_text(
                    &heading,
                    RectF::new(stage.x + pad_x, y, content_w, 26.0),
                    15.0,
                    500,
                    pal.text_secondary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                y += 36.0;
                if !hint.is_empty() {
                    gpu.draw_text(
                        hint,
                        RectF::new(stage.x + pad_x, y - 8.0, content_w, 22.0),
                        13.5,
                        400,
                        pal.text_muted,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                    y += 28.0;
                }
            }
            if state.search_term_shown.is_empty() {
                y = render_search_start(gpu, state, pal, stage.x + pad_x, y, content_w, stage, frame);
            }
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
            let songs = Arc::new(state.search_songs.clone());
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
                y += 20.0;
            }
            let playlists = state.search_playlists.clone();
            if !playlists.is_empty() {
                gpu.draw_text(
                    "播放列表",
                    RectF::new(stage.x + pad_x, y, content_w, 26.0),
                    17.5,
                    700,
                    pal.text_primary,
                    false,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                    false,
                );
                y += 34.0;
                y = render_card_grid(gpu, state, pal, "srch-pl", &playlists, stage.x + pad_x, y, content_w, stage, frame);
            }
        }
        ActiveView::Albums => {
            let source = Arc::clone(&state.lib_albums);
            let albums = state.album_view.get(&source, &state.library_filter, state.album_order);
            y = render_library_header(gpu, state, pal, "專輯", "張", source.len(), albums.len(), stage.x + pad_x, y, content_w, stage, frame);
            y = render_card_grid(gpu, state, pal, "lib-al", &albums, stage.x + pad_x, y, content_w, stage, frame);
        }
        ActiveView::Songs => {
            let source = Arc::clone(&state.lib_songs);
            let songs = state.song_view.get(&source, &state.library_filter, state.song_order);
            y = render_library_header(gpu, state, pal, "歌曲", "首", source.len(), songs.len(), stage.x + pad_x, y, content_w, stage, frame);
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
            let songs = Arc::clone(&state.recent_tracks);
            if songs.is_empty() {
                let (heading, hint) = match state.library_status {
                    LibraryStatus::Loading => ("正在載入…", ""),
                    LibraryStatus::Failed => ("無法載入最近播放", "請檢查網路連線，再重新開啟 Nyx"),
                    _ => ("還沒有最近播放的歌曲", "播放過的歌曲會出現在這裡"),
                };
                y = render_empty_note(gpu, pal, heading, hint, stage.x + pad_x, y, content_w);
            }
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
                gpu.set_brush(pal.on_accent);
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
                    pal.on_accent,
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

                if let Some(card) = state.detail_playlist().cloned() {
                    let btn_more = RectF::new(btn_shuf.right() + 12.0, y + 154.0, 38.0, 38.0);
                    let hov = stage.contains(state.mouse_x, state.mouse_y)
                        && btn_more.contains(state.mouse_x, state.mouse_y);
                    gpu.fill_squircle(btn_more, 19.0, if hov { pal.card_hover } else { pal.card_bg });
                    gpu.stroke_squircle(btn_more, 19.0, pal.border_bright, 1.0);
                    gpu.set_brush(pal.text_primary);
                    draw_icon(
                        &gpu.dc,
                        &gpu.d2d_factory,
                        &gpu.round_stroke,
                        Icon::More,
                        btn_more.x + 19.0,
                        btn_more.y + 19.0,
                        16.0,
                        &gpu.brush.clone().into(),
                    );
                    frame.push_hit(
                        btn_more,
                        UiAction::OpenPlaylistMenu(card, btn_more.x + 180.0, btn_more.bottom() + 6.0),
                        true,
                    );
                }

                let already_saved = state
                    .playlists
                    .iter()
                    .chain(state.lib_albums.iter())
                    .any(|c| c.id == detail.id);
                if !detail.col_type.starts_with("library-") && !detail.id.is_empty() && !already_saved {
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
                    let note = if state.loading_text.is_some() {
                        "正在載入曲目列表…"
                    } else {
                        "這裡還沒有歌曲"
                    };
                    y = render_empty_note(gpu, pal, note, "", stage.x + pad_x, y, content_w);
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
                    gpu.set_brush(pal.on_accent);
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
                        pal.on_accent,
                        false,
                        DWRITE_TEXT_ALIGNMENT_LEADING,
                        false,
                    );
                    frame.push_hit(
                        btn_play,
                        UiAction::PlayTrack {
                            tracks: Arc::new(artist.top_songs.clone()),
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
                            tracks: Arc::new(artist.top_songs.clone()),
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
                            &Arc::new(artist.top_songs.clone()),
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

    // Room to scroll the last row clear of the floating playbar.
    let bottom_room = if pal.flat { 28.0 } else { 118.0 };
    let content_total_h = (y + state.page_scroll.pos) - stage.y + bottom_room;
    state.page_scroll_max = (content_total_h - stage.h).max(0.0);
}

/// A single-line search or filter box bound to one of the text inputs.
pub(super) struct SearchField<'a> {
    pub rect: RectF,
    /// Area in which the pointer counts, for fields inside a scrolled page.
    pub clip: RectF,
    pub input: InputField,
    pub id: &'a str,
    pub placeholder: &'a str,
    pub text_size: f32,
    /// Another field shows the same input, and the caret is drawn there.
    pub passive: bool,
    pub on_clear: Option<UiAction>,
}

pub(super) fn render_search_field(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    f: SearchField,
    frame: &mut UiFrame,
) {
    let r = f.rect;
    let value = match f.input {
        InputField::LibraryFilter => state.library_filter.as_str(),
        _ => state.search_query.as_str(),
    };
    let focused = state.focused_input == f.input && !f.passive;
    let radius = (r.h * 0.3).min(14.0);
    gpu.fill_squircle(r, radius, pal.input_bg);
    gpu.stroke_squircle(
        r,
        radius,
        if focused { pal.accent_ink } else { pal.border_subtle },
        if focused { 1.4 } else { 1.0 },
    );
    gpu.set_brush(if focused { pal.accent_ink } else { pal.text_muted });
    let icon_x = r.h * 0.47;
    draw_icon(
        &gpu.dc,
        &gpu.d2d_factory,
        &gpu.round_stroke,
        Icon::Search,
        r.x + icon_x,
        r.y + r.h * 0.5,
        f.text_size + 1.5,
        &gpu.brush.clone().into(),
    );

    let clear_sz = 22.0;
    let text_x = icon_x * 2.0 - 2.0;
    let text_end = if f.on_clear.is_some() { clear_sz + 12.0 } else { 8.0 };
    let text_r = RectF::new(r.x + text_x, r.y, r.w - text_x - text_end, r.h);
    let value_len = value.encode_utf16().count();
    let sel_id = fnv1a64(f.id, 1, 0);
    let selection = if value.is_empty() {
        None
    } else if focused && state.input_all_selected {
        Some((0, value_len))
    } else {
        state
            .text_selection
            .as_ref()
            .filter(|s| s.id == sel_id && s.anchor != s.caret)
            .map(|s| (s.anchor, s.caret))
    };
    if let Some((from, to)) = selection {
        let mut hl = pal.accent_solid;
        hl.a = if pal.is_light { 0.30 } else { 0.44 };
        gpu.draw_text_selection_highlight(
            value,
            text_r,
            f.text_size,
            400,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            from,
            to,
            hl,
        );
    }
    // The large field keeps its hint until something is typed, since it opens focused.
    let hint_when_focused = r.h > 40.0;
    let shown = if !value.is_empty() {
        value
    } else if focused && !hint_when_focused {
        ""
    } else {
        f.placeholder
    };
    // Leave room for the caret in front of the hint.
    let hint_dx = if value.is_empty() && focused { 4.0 } else { 0.0 };
    gpu.draw_text(
        shown,
        RectF::new(text_r.x + hint_dx, text_r.y, text_r.w - hint_dx, text_r.h),
        f.text_size,
        400,
        if value.is_empty() { pal.text_muted } else { pal.text_primary },
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    if focused && !state.input_all_selected {
        gpu.draw_text_caret(
            value,
            text_r,
            f.text_size,
            400,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            value_len,
            pal.accent_ink,
        );
    }
    frame.push_hit(r, UiAction::FocusInput(f.input), true);
    frame.push_selectable(
        sel_id,
        text_r,
        value,
        f.text_size,
        400,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        true,
    );
    if let Some(action) = f.on_clear.filter(|_| !value.is_empty()) {
        let inset = ((r.h - clear_sz) * 0.5).min(10.0);
        let clear_r = RectF::new(
            r.right() - clear_sz - inset,
            r.y + (r.h - clear_sz) * 0.5,
            clear_sz,
            clear_sz,
        );
        let (mx, my) = (state.mouse_x, state.mouse_y);
        let hov = f.clip.contains(mx, my) && clear_r.contains(mx, my);
        if hov {
            gpu.fill_squircle(clear_r, 11.0, pal.hover_wash);
        }
        gpu.set_brush(if hov { pal.text_primary } else { pal.text_muted });
        draw_icon(
            &gpu.dc,
            &gpu.d2d_factory,
            &gpu.round_stroke,
            Icon::WinClose,
            clear_r.x + 11.0,
            clear_r.y + 11.0,
            9.0,
            &gpu.brush.clone().into(),
        );
        frame.push_hit(clear_r, action, true);
    }
}

/// The search page, with its own search box, is what the main area shows.
pub(super) fn search_page_visible(state: &AppState) -> bool {
    let signed_in = match state.active_platform {
        ActivePlatform::AppleMusic => am_api::is_authorized(),
        ActivePlatform::Spotify => spotify_api::is_authorized(),
    };
    signed_in && state.active_view == ActiveView::Search && !state.immersive_open
}

/// Number of columns and their width, so that a grid always fills `avail_w`.
fn grid_columns(avail_w: f32, min_w: f32, gap: f32) -> (usize, f32) {
    let cols = ((avail_w + gap) / (min_w + gap)).floor().max(1.0);
    (cols as usize, (avail_w - gap * (cols - 1.0)) / cols)
}

/// Smallest cover in a card grid. Wide windows get larger covers, not only more of them.
fn min_cover_w(avail_w: f32) -> f32 {
    (avail_w / 7.6).clamp(150.0, 210.0)
}

const GRID_GAP_X: f32 = 22.0;
const GRID_GAP_Y: f32 = 26.0;
/// How far the hover background reaches beyond a card.
const CARD_OUTSET: f32 = 10.0;
/// Keeps that background clear of the heading above the first row.
const GRID_TOP: f32 = 6.0;

/// Search page before anything was searched: recent searches, then albums to browse.
#[allow(clippy::too_many_arguments)]
fn render_search_start(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    x0: f32,
    mut y: f32,
    avail_w: f32,
    clip_stage: RectF,
    frame: &mut UiFrame,
) -> f32 {
    let mx = state.mouse_x;
    let my = state.mouse_y;
    let in_stage = clip_stage.contains(mx, my);

    let recent = state.settings.recent_searches.clone();
    if !recent.is_empty() {
        let title_w = gpu.measure_text("最近搜尋", 17.5, 700);
        gpu.draw_text(
            "最近搜尋",
            RectF::new(x0, y, title_w, 26.0),
            17.5,
            700,
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        let clear_r = RectF::new(x0 + title_w + 8.0, y + 1.0, 44.0, 24.0);
        let clear_hov = in_stage && clear_r.contains(mx, my);
        if clear_hov {
            gpu.fill_squircle(clear_r, 8.0, pal.hover_wash);
        }
        gpu.draw_text(
            "清除",
            clear_r,
            12.0,
            500,
            if clear_hov { pal.text_primary } else { pal.text_muted },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(clear_r, UiAction::ClearRecentSearches, true);
        y += 36.0;

        let chip_h = 32.0;
        let mut x = x0;
        for term in recent {
            let chip_w = (gpu.measure_text(&term, 13.0, 500) + 28.0).min(avail_w.min(280.0));
            if x > x0 && x + chip_w > x0 + avail_w {
                x = x0;
                y += chip_h + 8.0;
            }
            let chip = RectF::new(x, y, chip_w, chip_h);
            let hov = in_stage && chip.contains(mx, my);
            gpu.fill_squircle(chip, 16.0, if hov { pal.card_hover } else { pal.card_bg });
            gpu.stroke_squircle(
                chip,
                16.0,
                if hov { pal.border_bright } else { pal.border_subtle },
                1.0,
            );
            gpu.draw_text(
                &term,
                RectF::new(chip.x + 14.0, chip.y, chip.w - 28.0, chip.h),
                13.0,
                500,
                pal.text_primary,
                false,
                DWRITE_TEXT_ALIGNMENT_LEADING,
                false,
            );
            frame.push_hit(chip, UiAction::SearchFor(term), true);
            x += chip_w + 8.0;
        }
        y += chip_h + 26.0;
    }

    let albums = state.top_albums.clone();
    if !albums.is_empty() {
        gpu.draw_text(
            discover_labels(state.active_platform).1,
            RectF::new(x0, y, avail_w, 26.0),
            17.5,
            700,
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        y += 34.0;
        y = render_card_grid(gpu, state, pal, "srch-top", &albums, x0, y, avail_w, clip_stage, frame);
    }
    y
}

#[allow(clippy::too_many_arguments)]
fn render_empty_note(
    gpu: &mut GpuEngine,
    pal: Palette,
    heading: &str,
    hint: &str,
    x0: f32,
    mut y: f32,
    avail_w: f32,
) -> f32 {
    gpu.draw_text(
        heading,
        RectF::new(x0, y, avail_w, 26.0),
        15.0,
        600,
        pal.text_secondary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    y += 28.0;
    if !hint.is_empty() {
        gpu.draw_text(
            hint,
            RectF::new(x0, y, avail_w, 22.0),
            13.0,
            400,
            pal.text_muted,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        y += 26.0;
    }
    y
}

/// Title, item count, sort choices and filter box of a library page.
#[allow(clippy::too_many_arguments)]
fn render_library_header(
    gpu: &mut GpuEngine,
    state: &AppState,
    pal: Palette,
    noun: &str,
    counter: &str,
    total: usize,
    shown: usize,
    x0: f32,
    mut y: f32,
    avail_w: f32,
    clip_stage: RectF,
    frame: &mut UiFrame,
) -> f32 {
    let (mx, my) = (state.mouse_x, state.mouse_y);
    let in_stage = clip_stage.contains(mx, my);
    let title = format!("資料庫{noun}");
    let title_w = gpu.measure_text(&title, 24.0, 700);
    gpu.draw_text(
        &title,
        RectF::new(x0, y, avail_w, 34.0),
        24.0,
        700,
        pal.text_primary,
        false,
        DWRITE_TEXT_ALIGNMENT_LEADING,
        false,
    );
    let filter = state.library_filter.trim();
    if total > 0 {
        let mut count = if filter.is_empty() {
            format!("{total} {counter}")
        } else {
            format!("{shown} / {total} {counter}")
        };
        if state.library_status == LibraryStatus::Partial {
            count.push_str("，繼續載入中…");
        }
        gpu.draw_text(
            &count,
            RectF::new(x0 + title_w + 12.0, y + 4.0, (avail_w - title_w - 12.0).max(0.0), 30.0),
            13.0,
            500,
            pal.text_muted,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
    }
    y += 46.0;

    if total == 0 {
        let (heading, hint) = match state.library_status {
            LibraryStatus::Loading | LibraryStatus::Partial => (format!("正在載入{noun}…"), ""),
            LibraryStatus::Failed => {
                (format!("無法載入{noun}"), "請檢查網路連線，再重新開啟 Nyx")
            }
            LibraryStatus::Ready => (
                format!("資料庫裡還沒有{noun}"),
                "在歌曲選單或專輯頁面按「加入資料庫」，就會出現在這裡",
            ),
        };
        return render_empty_note(gpu, pal, &heading, hint, x0, y, avail_w);
    }

    let is_albums = state.active_view == ActiveView::Albums;
    let order = if is_albums { state.album_order } else { state.song_order };
    let choices: &[(LibrarySort, &str)] = if is_albums {
        &[
            (LibrarySort::Service, "預設"),
            (LibrarySort::Title, "名稱"),
            (LibrarySort::Artist, "藝人"),
        ]
    } else {
        &[
            (LibrarySort::Service, "預設"),
            (LibrarySort::Title, "歌名"),
            (LibrarySort::Artist, "藝人"),
            (LibrarySort::Album, "專輯"),
            (LibrarySort::Duration, "時長"),
        ]
    };
    const BAR_H: f32 = 32.0;
    let mut x = x0;
    for &(key, label) in choices {
        let active = order.key == key;
        let text = match (active, order.descending) {
            (true, false) => format!("{label} ↑"),
            (true, true) => format!("{label} ↓"),
            _ => label.to_string(),
        };
        // Sized for the arrow so the row does not shift when the choice changes.
        let chip_w = gpu.measure_text(&format!("{label} ↓"), 12.5, 600) + 24.0;
        let chip = RectF::new(x, y, chip_w, BAR_H);
        let hov = in_stage && chip.contains(mx, my);
        if active {
            gpu.fill_squircle(chip, 10.0, pal.accent_soft);
        } else if hov {
            gpu.fill_squircle(chip, 10.0, pal.hover_wash);
        }
        gpu.draw_text(
            &text,
            chip,
            12.5,
            if active { 600 } else { 500 },
            if active {
                pal.accent_ink
            } else if hov {
                pal.text_primary
            } else {
                pal.text_secondary
            },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        frame.push_hit(chip, UiAction::SetLibraryOrder(order.choose(key)), true);
        x += chip_w + 4.0;
    }

    let box_w = (avail_w - (x - x0) - 12.0).clamp(120.0, 240.0);
    let box_r = RectF::new(x0 + avail_w - box_w, y, box_w, BAR_H);
    render_search_field(
        gpu,
        state,
        pal,
        SearchField {
            rect: box_r,
            clip: clip_stage,
            input: InputField::LibraryFilter,
            id: "input:library_filter",
            placeholder: &format!("篩選{noun}…"),
            text_size: 12.5,
            passive: false,
            on_clear: Some(UiAction::ClearLibraryFilter),
        },
        frame,
    );
    y += BAR_H + 18.0;

    if shown == 0 {
        let heading = format!("找不到符合「{filter}」的{noun}");
        y = render_empty_note(gpu, pal, &heading, "", x0, y, avail_w);
    }
    y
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
    let (cols, card_w) = grid_columns(avail_w, min_cover_w(avail_w), GRID_GAP_X);
    let card_h = card_w + 52.0;
    let y0 = y0 + GRID_TOP;
    let mx = state.mouse_x;
    let my = state.mouse_y;

    for (i, card) in cards.iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let cx = x0 + (col as f32) * (card_w + GRID_GAP_X);
        let cy = y0 + (row as f32) * (card_h + GRID_GAP_Y);
        let cr = RectF::new(
            cx - CARD_OUTSET,
            cy - CARD_OUTSET,
            card_w + CARD_OUTSET * 2.0,
            card_h + CARD_OUTSET * 2.0,
        );

        // Viewport culling: skip off-screen cards completely!
        if cr.bottom() < clip_stage.y - 40.0 || cr.y > clip_stage.bottom() + 40.0 {
            continue;
        }

        let hov = clip_stage.contains(mx, my) && cr.contains(mx, my);
        let card_key = format!("{section_id}:{i}");
        // Flights aim at the resting place, not at where the card is while it moves.
        state.card_rects.insert(card_key.clone(), RectF::new(cx, cy, card_w, card_w));

        let lit = state.hover_fade(&card_key, hov);
        let from_top = ((cy - clip_stage.y) / card_h).max(0.0);
        let (enter_a, enter_dy) = state.page_entrance(from_top * 2.4 + col as f32 * 0.8);
        let pal = pal.scaled(enter_a);
        let cy = cy + enter_dy;
        let cr = RectF::new(cr.x, cr.y + enter_dy, cr.w, cr.h);
        if lit > 0.0 {
            gpu.fill_squircle(cr, 16.0, pal.scaled(lit).card_hover);
        }
        let lift = if pal.flat { 0.0 } else { 4.0 * lit };
        let art_r = RectF::new(cx, cy - lift, card_w, card_w);
        if !card.artwork.is_empty() {
            state.ensure_art_loaded(&card.artwork);
        }

        // Pure-D2D downward-offset soft elevation shadow (zero D2D<->D3D11 flush per card!) + Squircle cover
        let hide_card_art = state
            .artwork_flight
            .as_ref()
            .is_some_and(|f| matches!(&f.target, FlightTarget::Card(k) if k == &card_key));
        if !hide_card_art {
            let sh_a = if pal.is_light { lerp(0.10, 0.18, lit) } else { lerp(0.28, 0.46, lit) } * pal.alpha;
            if !pal.flat {
                gpu.fill_squircle(
                    RectF::new(art_r.x + 2.0, art_r.y + 6.0 + lift, art_r.w - 4.0, art_r.h - 2.0),
                    10.0,
                    color_rgba(0x000000, sh_a),
                );
            }
            gpu.draw_squircle_artwork(art_r, 10.0, &card.artwork, pal.card_hover, pal.alpha);
        }

        // Station `((o)) 電台` badge
        let is_station = card.col_type == "stations" || card.id.starts_with("ra.");
        if is_station {
            let br = RectF::new(art_r.x + 8.0, art_r.y + 8.0, 52.0, 20.0);
            gpu.fill_squircle(br, 10.0, color_rgba(0x10121a, 0.78 * pal.alpha));
            gpu.stroke_squircle(br, 10.0, color_rgba(0xffffff, 0.18 * pal.alpha), 0.75);
            gpu.set_brush(color_rgba(0xffffff, pal.alpha));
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
                color_rgba(0xffffff, pal.alpha),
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
        if lit > 0.0 || hov {
            let pb = RectF::new(art_r.right() - 46.0, art_r.bottom() - 46.0, 38.0, 38.0);
            let (size, c) = (lerp(0.6, 1.0, lit), pal.scaled(lit));
            let disc = RectF::new(pb.x + 19.0 * (1.0 - size), pb.y + 19.0 * (1.0 - size), 38.0 * size, 38.0 * size);
            gpu.fill_squircle(disc, 19.0 * size, c.accent_solid);
            gpu.set_brush(c.on_accent);
            draw_icon(
                &gpu.dc,
                &gpu.d2d_factory,
                &gpu.round_stroke,
                Icon::Play,
                pb.x + 20.0,
                pb.y + 19.0,
                15.0 * size,
                &gpu.brush.clone().into(),
            );
            if hov {
                frame.push_hit(
                    pb,
                    UiAction::PlayCollection(card.col_type.clone(), card.id.clone()),
                    true,
                );
            }
        }

        // Card Title & Subtitle
        let sub = if card.subtitle.trim().is_empty() && is_station {
            "Apple Music 電台"
        } else {
            card.subtitle.as_str()
        };
        gpu.draw_text(
            &card.name,
            RectF::new(cx + 1.0, cy + card_w + 10.0, card_w - 2.0, 20.0),
            13.5,
            600,
            pal.text_primary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
        gpu.draw_text(
            sub,
            RectF::new(cx + 1.0, cy + card_w + 30.0, card_w - 2.0, 18.0),
            11.5,
            400,
            pal.text_secondary,
            false,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        );
    }

    let rows = (cards.len() + cols - 1) / cols;
    y0 + (rows as f32) * (card_h + GRID_GAP_Y)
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
    let (cols, card_w) = grid_columns(avail_w, min_cover_w(avail_w) * 0.75, GRID_GAP_X);
    let card_h = card_w + 56.0;
    let y0 = y0 + GRID_TOP;
    let mx = state.mouse_x;
    let my = state.mouse_y;

    for (i, card) in artists.iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let cx = x0 + (col as f32) * (card_w + GRID_GAP_X);
        let cy = y0 + (row as f32) * (card_h + GRID_GAP_Y);
        let cr = RectF::new(
            cx - CARD_OUTSET,
            cy - CARD_OUTSET,
            card_w + CARD_OUTSET * 2.0,
            card_h + CARD_OUTSET * 2.0,
        );
        if cr.bottom() < clip_stage.y - 40.0 || cr.y > clip_stage.bottom() + 40.0 {
            continue;
        }
        let hov = clip_stage.contains(mx, my) && cr.contains(mx, my);
        let lit = state.hover_fade(&format!("artist:{}", card.name), hov);
        let from_top = ((cy - clip_stage.y) / card_h).max(0.0);
        let (enter_a, enter_dy) = state.page_entrance(from_top * 2.4 + col as f32 * 0.8);
        let pal = pal.scaled(enter_a);
        let cy = cy + enter_dy;
        let cr = RectF::new(cr.x, cr.y + enter_dy, cr.w, cr.h);
        if lit > 0.0 {
            gpu.fill_squircle(cr, 16.0, pal.scaled(lit).card_hover);
        }
        if !card.artwork.is_empty() {
            state.ensure_art_loaded(&card.artwork);
        }
        let av_sz = card_w;
        let av_r = RectF::new(cx, cy, av_sz, av_sz);
        gpu.draw_squircle_artwork(av_r, av_sz * 0.5, &card.artwork, pal.card_hover, pal.alpha);
        gpu.stroke_squircle(av_r, av_sz * 0.5, pal.border_subtle, 1.0);
        gpu.draw_text(
            &card.name,
            RectF::new(cx, av_r.bottom() + 11.0, card_w, 22.0),
            13.5,
            600,
            if hov { pal.accent_ink } else { pal.text_primary },
            false,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        );
        gpu.draw_text(
            "藝人",
            RectF::new(cx, av_r.bottom() + 33.0, card_w, 18.0),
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
    y0 + (rows as f32) * (card_h + GRID_GAP_Y)
}

#[allow(clippy::too_many_arguments)]
fn render_track_rows(
    gpu: &mut GpuEngine,
    state: &mut AppState,
    pal: Palette,
    tracks: &Arc<Vec<AgentTrack>>,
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
    let origin = match state.detail_playlist() {
        Some(card) if card.can_edit && state.active_view == ActiveView::Detail => {
            TrackOrigin::Playlist(card.clone())
        }
        _ => TrackOrigin::None,
    };

    for (idx, tr) in tracks.iter().enumerate() {
        let ry = y0 + (idx as f32) * pitch;
        let rr = RectF::new(x0, ry, w, row_h);
        // Zero-cost O(1) viewport culling
        if rr.bottom() < clip_stage.y - 40.0 || rr.y > clip_stage.bottom() + 40.0 {
            continue;
        }
        let is_now = !active_id.is_empty() && tr.effective_id() == active_id;
        let hov = clip_stage.contains(mx, my) && rr.contains(mx, my);
        let lit = state.hover_fade(&format!("row:{idx}:{}", tr.effective_id()), hov && !is_now);
        let (enter_a, enter_dy) = state.page_entrance((ry - clip_stage.y).max(0.0) / pitch * 0.8);
        let pal = pal.scaled(enter_a);
        let rr = RectF::new(rr.x, rr.y + enter_dy, rr.w, rr.h);
        if is_now {
            gpu.fill_squircle(rr, 11.0, pal.accent_soft);
        } else if lit > 0.0 {
            gpu.fill_squircle(rr, 11.0, pal.scaled(lit).hover_wash);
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
                tracks: Arc::clone(tracks),
                idx,
                shuffle: false,
            },
            true,
        );
        frame.push_context(rr, ContextTarget::Track(tr.clone(), origin.clone()));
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
                UiAction::OpenTrackMenu(tr.clone(), more_r.right(), more_r.bottom() + 4.0, origin.clone()),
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
    let badge = RectF::new(px, y, gpu.measure_text("Apple Music", 11.0, 600) + 34.0, 24.0);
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
        "Apple Music",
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
        "會開啟 Apple Music 官方的登入視窗，登入完成後視窗會自動關閉。",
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
            "▸ 進階：手動貼上 media-user-token"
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
    let badge = RectF::new(px, y, gpu.measure_text("Spotify", 11.0, 600) + 34.0, 24.0);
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
        "Spotify",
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
        "會開啟瀏覽器讓你授權，完成後就能在 Nyx 直接播放 Spotify。",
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
        EmbeddedPlayerStatus::Connecting => "正在連線到 Spotify…",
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
        "需要 Spotify Premium。登入資訊保存在這台電腦，下次會自動連線。",
        RectF::new(px, y, pw, 20.0),
        11.0,
        400,
        pal.text_muted,
        false,
        DWRITE_TEXT_ALIGNMENT_CENTER,
        false,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grids_fill_the_width_at_every_window_size() {
        for w in (200..3400).step_by(7) {
            let w = w as f32;
            let min = min_cover_w(w);
            let (cols, card_w) = grid_columns(w, min, GRID_GAP_X);
            let used = cols as f32 * card_w + (cols as f32 - 1.0) * GRID_GAP_X;
            assert!((used - w).abs() < 0.1, "{used} of {w}");
            assert!(card_w >= min - 0.1, "cover {card_w} at {w}");
        }
    }
}
