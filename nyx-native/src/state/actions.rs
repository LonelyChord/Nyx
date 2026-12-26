use super::*;

impl AppState {
    // ---- Dual-Platform API & Playback Controls ----

    pub fn send_control(&mut self, action: &str, value: Option<f64>) {
        if matches!(action, "next" | "prev") {
            self.note_manual_skip();
        }
        // Optimistic shuffle/repeat: update the snapshot immediately so a
        // rapid second click computes its target from the new value instead
        // of re-sending the same one. Server snapshots are held off for a
        // short window (see shuffle_repeat_hold_until) until they catch up.
        match action {
            "shuffle" => {
                if let Some(v) = value {
                    self.snap.shuffle_mode = if v > 0.5 { 1 } else { 0 };
                    self.shuffle_repeat_hold_until =
                        Some(Instant::now() + Duration::from_millis(2500));
                }
            }
            "prev" => self.song_face.back_at = Some(Instant::now()),
            "repeat" => {
                if let Some(v) = value {
                    self.snap.repeat_mode = v.round().clamp(0.0, 2.0) as u8;
                    self.shuffle_repeat_hold_until =
                        Some(Instant::now() + Duration::from_millis(2500));
                }
            }
            _ => {}
        }
        if self.active_platform == ActivePlatform::Spotify {
            let sp_act = if action == "toggle" {
                let cur = self.smooth_position_sec();
                let next_play = !self.snap.playing;
                self.snap.position_sec = cur;
                self.snap.playing = next_play;
                self.snap_synced_at = Instant::now();
                if next_play { "play" } else { "pause" }
            } else {
                action
            }
            .to_string();
            let starting_play = sp_act == "play";
            let _ = self.playback_cmd_tx.send(PlaybackCmd::SpotifyControl {
                action: sp_act,
                value,
                starting_play,
            });
            return;
        }
        let will_play_am = action == "play" || (action == "toggle" && !self.snap.playing);
        if will_play_am {
            spotify_soloist::pause_local();
            spotify_player::pause_local();
        }
        let _ = self.playback_cmd_tx.send(PlaybackCmd::AppleControl {
            action: action.to_string(),
            value,
        });
    }

    pub fn play_tracks(&mut self, tracks: Arc<Vec<AgentTrack>>, start_index: usize, shuffle: bool) {
        let tracks = Arc::unwrap_or_clone(tracks);
        if self.active_platform == ActivePlatform::Spotify {
            let pref_dev = self
                .spotify_active_device
                .as_ref()
                .map(|d| d.id.clone())
                .or_else(|| {
                    self.spotify_devices
                        .iter()
                        .find(|d| d.name == spotify_player::EMBEDDED_DEVICE_NAME)
                        .map(|d| d.id.clone())
                });
            let _ = self.playback_cmd_tx.send(PlaybackCmd::SpotifyPlayTracks {
                tracks,
                start_index,
                shuffle,
                pref_dev,
            });
            return;
        }
        // Pause Spotify in background if linked or embedded engine is running
        spotify_soloist::pause_local();
        spotify_player::pause_local();
        if spotify_api::is_authorized() {
            let _ = self.playback_cmd_tx.send(PlaybackCmd::SpotifyControl {
                action: "pause".to_string(),
                value: None,
                starting_play: false,
            });
        }
        let _ = self.playback_cmd_tx.send(PlaybackCmd::ApplePlayTracks {
            tracks,
            start_index,
            shuffle,
        });
    }

    pub fn play_collection_now(&self, col_type: String, id: String) {
        if self.active_platform == ActivePlatform::Spotify || col_type.starts_with("spotify-") {
            let pref_dev = self
                .spotify_active_device
                .as_ref()
                .map(|d| d.id.clone())
                .or_else(|| {
                    self.spotify_devices
                        .iter()
                        .find(|d| d.name == spotify_player::EMBEDDED_DEVICE_NAME)
                        .map(|d| d.id.clone())
                });
            let _ = self
                .playback_cmd_tx
                .send(PlaybackCmd::SpotifyPlayCollection {
                    col_type,
                    id,
                    pref_dev,
                });
            return;
        }
        let is_station = col_type == "stations" || col_type == "station" || id.starts_with("ra.");
        spotify_soloist::pause_local();
        spotify_player::pause_local();
        if is_station {
            let _ = self.tx.send(UiMsg::Toast {
                text: "正在啟動電台…".to_string(),
                is_error: false,
            });
        }
        let _ = self
            .playback_cmd_tx
            .send(PlaybackCmd::ApplePlayCollection {
                col_type,
                id,
                is_station,
            });
    }

    pub fn play_spotify_queue_index(&mut self, idx: usize) {
        let _ = self
            .playback_cmd_tx
            .send(PlaybackCmd::SpotifyQueueIndex { idx });
    }

    /// Whether the upcoming songs can be removed and reordered.
    pub fn can_edit_queue(&self) -> bool {
        match self.active_platform {
            ActivePlatform::AppleMusic => self.snap.connected,
            ActivePlatform::Spotify => spotify_soloist::is_ready(),
        }
    }

    pub fn edit_queue(&mut self, edit: QueueEdit) {
        self.track_menu = None;
        // Show the result at once; the engine's own list replaces it shortly after.
        let base = self.snap.queue.first().map_or(0, |q| q.queue_index);
        let current = self.snap.queue.iter().position(|q| q.is_current);
        let local = match edit.clone() {
            batch @ QueueEdit::Batch { .. } => batch,
            QueueEdit::Remove { index, id } => QueueEdit::Remove {
                index: index.saturating_sub(base),
                id,
            },
            QueueEdit::Move { from, to, id } => QueueEdit::Move {
                from: from.saturating_sub(base),
                to: to.saturating_sub(base),
                id,
            },
        };
        let mut tracks: Vec<AgentTrack> =
            self.snap.queue.iter().map(|q| q.track.clone()).collect();
        if am_agent::apply_queue_edit(&mut tracks, current.map_or(0, |i| i + 1), &local).is_err() {
            return;
        }
        self.snap.queue = tracks
            .into_iter()
            .enumerate()
            .map(|(i, track)| am_agent::QueueTrackItem {
                track,
                queue_index: base + i,
                is_current: Some(i) == current,
            })
            .collect();
        let _ = self.playback_cmd_tx.send(match self.active_platform {
            ActivePlatform::AppleMusic => PlaybackCmd::AppleQueueEdit(edit),
            ActivePlatform::Spotify => PlaybackCmd::SpotifyQueueEdit(edit),
        });
    }

    pub fn open_collection(&mut self, card: CollectionCard, card_key: Option<&str>) {
        if card.col_type == "spotify-artist"
            || card.col_type == "artists"
            || card.col_type == "artist"
        {
            self.open_artist(card.name, Some(card.id));
            return;
        }
        if card.col_type == "stations" || card.col_type == "station" || card.id.starts_with("ra.") {
            self.play_collection_now("stations".to_string(), card.id);
            return;
        }
        let now = Instant::now();
        self.detail_source_card_key = card_key.map(String::from);
        if let Some(key) = card_key {
            if self.settings.anim_speed > 0.01 {
                if let Some(fr) = self.card_rects.get(key).copied() {
                    let from_r = if key.starts_with("sb:") { 6.0 } else { 10.0 };
                    let dur = self.anim_dur(if self.is_moon() { 0.42 } else { 0.48 });
                    self.artwork_flight = Some(ArtworkFlight {
                        from_rect: fr,
                        from_radius: from_r,
                        to_radius: 16.0,
                        artwork_url: card.artwork.clone(),
                        target: FlightTarget::DetailHero,
                        track: {
                            let mut t = AnimTrack::settled(0.0, now);
                            t.set_target(1.0, dur, EaseKind::NyxSpring, now);
                            t
                        },
                    });
                }
            }
        }
        let same_detail = self.active_view == ActiveView::Detail;
        // Explicit loading flag: detail placeholder has empty tracks, so
        // without this an empty-but-loaded detail looks like endless loading.
        self.loading_text = Some(format!("正在載入「{}」…", card.name));
        self.detail = Some(CollectionDetail {
            id: card.id.clone(),
            col_type: card.col_type.clone(),
            name: card.name.clone(),
            subtitle: card.subtitle.clone(),
            artwork: card.artwork.clone(),
            tracks: Arc::default(),
        });
        if same_detail {
            self.trigger_page_transition(PageTransitionDir::Forward, if self.is_moon() { 0.36 } else { 0.48 });
            self.page_scroll.snap(0.0);
            if self.immersive_open || self.cinema_mode {
                self.set_immersive(false);
            }
        } else {
            self.navigate_to(ActiveView::Detail);
        }
        self.detail_gen += 1;
        let gen = self.detail_gen;
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify
            || card.col_type.starts_with("spotify-");
        let ctype = card.col_type;
        let cid = card.id;
        let fallback_name = card.name;
        let fallback_sub = card.subtitle;
        let fallback_art = card.artwork;
        self.rt.spawn(async move {
            if is_sp {
                match spotify_api::fetch_collection_detail(&ctype, &cid).await {
                    Ok(detail) => {
                        let _ = tx.send(UiMsg::DetailLoaded { gen, detail });
                    }
                    Err(e) => {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("載入失敗：{e}"),
                            is_error: true,
                        });
                    }
                }
                return;
            }
            match am_api::rpc_get_collection_detail(&json!({ "type": ctype, "id": cid })).await {
                Ok(resp) => {
                    let v = resp.get("detail").unwrap_or(&resp);
                    let tracks: Vec<AgentTrack> = v
                        .get("tracks")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(parse_track).collect())
                        .unwrap_or_default();
                    let detail = CollectionDetail {
                        id: cid,
                        col_type: ctype,
                        name: v
                            .get("name")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&fallback_name)
                            .to_string(),
                        subtitle: v
                            .get("subtitle")
                            .or_else(|| v.get("artist"))
                            .or_else(|| v.get("curator"))
                            .and_then(Value::as_str)
                            .unwrap_or(&fallback_sub)
                            .to_string(),
                        artwork: v
                            .get("artwork")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&fallback_art)
                            .to_string(),
                        tracks: Arc::new(tracks),
                    };
                    let _ = tx.send(UiMsg::DetailLoaded { gen, detail });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("載入失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    pub fn load_home(&self) {
        let tx = self.tx.clone();
        let plat = self.active_platform;
        if plat == ActivePlatform::Spotify {
            if !spotify_api::is_authorized() {
                return;
            }
            self.rt.spawn(async move {
                match spotify_api::fetch_home().await {
                    Ok((shelves, top_albums, top_playlists, top_songs)) => {
                        let _ = tx.send(UiMsg::HomeLoaded {
                            platform: ActivePlatform::Spotify,
                            shelves,
                            top_albums,
                            top_playlists,
                            top_songs,
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(UiMsg::SpotifyError(e));
                    }
                }
            });
            return;
        }
        self.rt.spawn(async move {
            let empty = json!({});
            let (home_res, prof) = tokio::join!(
                am_api::rpc_get_home(&empty),
                am_api::fetch_user_profile(),
            );
            if prof.is_some() {
                let _ = tx.send(UiMsg::ProfileSynced);
            }
            let home_v = match home_res {
                Ok(v) => Some(v),
                Err(e) => {
                    // Don't overwrite existing home content with empties.
                    let _ = tx.send(UiMsg::ContentLoadFailed {
                        platform: ActivePlatform::AppleMusic,
                        message: format!("Apple Music 首頁載入失敗：{e}"),
                    });
                    return;
                }
            };
            let mut shelves = Vec::new();
            if let Some(ref h) = home_v {
                if let Some(arr) = h.get("shelves").and_then(Value::as_array) {
                    for sh in arr {
                        let title = sh
                            .get("title")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string();
                        let items: Vec<CollectionCard> = sh
                            .get("items")
                            .and_then(Value::as_array)
                            .map(|a| a.iter().filter_map(|x| parse_card(x, "playlists")).collect())
                            .unwrap_or_default();
                        if !title.is_empty() && !items.is_empty() {
                            shelves.push(ShelfData { title, items });
                        }
                    }
                }
            }
            let top_albums = home_v
                .as_ref()
                .and_then(|d| d.get("topAlbums").and_then(Value::as_array))
                .map(|a| a.iter().filter_map(|x| parse_card(x, "albums")).collect())
                .unwrap_or_default();
            let top_playlists = home_v
                .as_ref()
                .and_then(|d| d.get("topPlaylists").and_then(Value::as_array))
                .map(|a| a.iter().filter_map(|x| parse_card(x, "playlists")).collect())
                .unwrap_or_default();
            let top_songs = home_v
                .as_ref()
                .and_then(|d| d.get("topSongs").and_then(Value::as_array))
                .map(|a| a.iter().filter_map(parse_track).collect())
                .unwrap_or_default();
            let _ = tx.send(UiMsg::HomeLoaded {
                platform: ActivePlatform::AppleMusic,
                shelves,
                top_albums,
                top_playlists,
                top_songs,
            });
        });
    }

    pub fn load_library(&mut self) {
        self.library_status = LibraryStatus::Loading;
        let tx = self.tx.clone();
        if self.active_platform == ActivePlatform::Spotify {
            if !spotify_api::is_authorized() {
                return;
            }
            self.rt.spawn(async move {
                match spotify_api::fetch_library().await {
                    Ok((playlists, albums, songs, recent)) => {
                        let _ = tx.send(UiMsg::LibraryLoaded {
                            platform: ActivePlatform::Spotify,
                            playlists,
                            albums,
                            songs,
                            recent,
                            status: LibraryStatus::Ready,
                        });
                    }
                    Err(e) => {
                        // Surface failure and clear loading instead of
                        // silently leaving the spinner up forever.
                        let _ = tx.send(UiMsg::LibraryFailed {
                            platform: ActivePlatform::Spotify,
                            message: format!("Spotify 曲庫載入失敗：{e}"),
                        });
                    }
                }
            });
            return;
        }
        self.rt.spawn(async move {
            let send = |v: &Value, status: LibraryStatus| {
                let list = |key: &str| {
                    v.get(key).and_then(Value::as_array).cloned().unwrap_or_default()
                };
                let cards = |key: &str, kind: &str| -> Vec<CollectionCard> {
                    list(key).iter().filter_map(|x| parse_card(x, kind)).collect()
                };
                let tracks = |key: &str| -> Vec<AgentTrack> {
                    list(key).iter().filter_map(parse_track).collect()
                };
                let _ = tx.send(UiMsg::LibraryLoaded {
                    platform: ActivePlatform::AppleMusic,
                    playlists: cards("playlists", "library-playlists"),
                    albums: cards("albums", "library-albums"),
                    songs: tracks("songs"),
                    recent: tracks("recentTracks"),
                    status,
                });
            };
            match am_api::rpc_get_library(|first| send(&first, LibraryStatus::Partial)).await {
                Ok(lib) => {
                    send(&lib, LibraryStatus::Ready);
                    if lib.get("complete").and_then(Value::as_bool) == Some(false) {
                        let _ = tx.send(UiMsg::Toast {
                            text: "部分資料庫內容沒有載入，請稍後重新開啟 Nyx".to_string(),
                            is_error: true,
                        });
                    }
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::LibraryFailed {
                        platform: ActivePlatform::AppleMusic,
                        message: format!("Apple Music 曲庫載入失敗：{e}"),
                    });
                }
            }
        });
    }

    /// Returns the search page to its start state (recent searches and suggestions).
    pub fn reset_search(&mut self) {
        if self.search_status == SearchStatus::Loading {
            self.loading_text = None;
        }
        self.search_gen += 1;
        self.search_status = SearchStatus::Done;
        self.search_query.clear();
        self.search_term_shown.clear();
        self.search_songs.clear();
        self.search_artists.clear();
        self.search_albums.clear();
        self.search_playlists.clear();
        self.page_scroll.snap(0.0);
    }

    pub fn run_search(&mut self) {
        let term = self.search_query.trim().to_string();
        if term.is_empty() {
            return;
        }
        self.navigate_to(ActiveView::Search);
        self.page_scroll.snap(0.0);
        self.search_gen += 1;
        let gen = self.search_gen;
        self.search_term_shown = term.clone();
        self.search_status = SearchStatus::Loading;
        self.search_songs.clear();
        self.search_artists.clear();
        self.search_albums.clear();
        self.search_playlists.clear();
        settings::remember_search(&mut self.settings.recent_searches, &term);
        self.save_settings();
        self.loading_text = Some(format!("搜尋「{term}」…"));
        let tx = self.tx.clone();
        let plat = self.active_platform;
        if plat == ActivePlatform::Spotify {
            self.rt.spawn(async move {
                match spotify_api::search(&term).await {
                    Ok((songs, artists, albums, playlists)) => {
                        let _ = tx.send(UiMsg::SearchLoaded {
                            gen,
                            platform: ActivePlatform::Spotify,
                            term,
                            songs,
                            artists,
                            albums,
                            playlists,
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(UiMsg::SearchFailed {
                            gen,
                            message: format!("Spotify 搜尋失敗：{e}"),
                        });
                    }
                }
            });
            return;
        }
        self.rt.spawn(async move {
            match am_api::rpc_search(&json!({ "term": term })).await {
                Ok(v) => {
                    let songs = v
                        .get("songs")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(parse_track).collect())
                        .unwrap_or_default();
                    let artists = v
                        .get("artists")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(|x| parse_card(x, "artists")).collect())
                        .unwrap_or_default();
                    let albums = v
                        .get("albums")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(|x| parse_card(x, "albums")).collect())
                        .unwrap_or_default();
                    let playlists = v
                        .get("playlists")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(|x| parse_card(x, "playlists")).collect())
                        .unwrap_or_default();
                    let _ = tx.send(UiMsg::SearchLoaded {
                        gen,
                        platform: ActivePlatform::AppleMusic,
                        term,
                        songs,
                        artists,
                        albums,
                        playlists,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::SearchFailed {
                        gen,
                        message: format!("搜尋失敗：{e}"),
                    });
                }
            }
        });
    }

    /// Opens the full Apple Music Artist Detail page (avatar, genres, bio, station, top songs, albums & singles).
    pub fn open_artist(&mut self, artist_name: String, artist_id: Option<String>) {
        let clean_name = artist_name.trim().to_string();
        if clean_name.is_empty() && artist_id.as_deref().unwrap_or("").is_empty() {
            return;
        }
        let same_artist = self.active_view == ActiveView::Artist;
        self.artist_detail = Some(ArtistDetail {
            id: artist_id.clone().unwrap_or_default(),
            name: clean_name.clone(),
            artwork: String::new(),
            genres: Vec::new(),
            bio: String::new(),
            station_id: String::new(),
            top_songs: Vec::new(),
            albums: Vec::new(),
            singles: Vec::new(),
        });
        self.loading_text = Some(format!("正在載入藝人「{clean_name}」…"));
        if same_artist {
            self.trigger_page_transition(PageTransitionDir::Forward, if self.is_moon() { 0.36 } else { 0.48 });
            self.page_scroll.snap(0.0);
            if self.immersive_open || self.cinema_mode {
                self.set_immersive(false);
            }
        } else {
            self.navigate_to(ActiveView::Artist);
        }

        self.artist_gen += 1;
        let gen = self.artist_gen;
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify;
        self.rt.spawn(async move {
            if is_sp {
                match spotify_api::fetch_artist_detail(&clean_name, artist_id.as_deref()).await {
                    Ok(detail) => {
                        let _ = tx.send(UiMsg::ArtistLoaded { gen, artist: detail });
                    }
                    Err(e) => {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("無法載入 Spotify 藝人頁面：{e}"),
                            is_error: true,
                        });
                    }
                }
                return;
            }
            let params = json!({
                "artistId": artist_id.unwrap_or_default(),
                "artistName": clean_name,
                "lang": "zh-TW"
            });
            match am_api::rpc_get_artist_detail(&params).await {
                Ok(resp) => {
                    let a = resp.get("artist").unwrap_or(&resp);
                    let detail = ArtistDetail {
                        id: a.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                        name: a
                            .get("name")
                            .and_then(Value::as_str)
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&clean_name)
                            .to_string(),
                        artwork: a.get("artwork").and_then(Value::as_str).unwrap_or("").to_string(),
                        genres: a
                            .get("genres")
                            .and_then(Value::as_array)
                            .map(|arr| arr.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                            .unwrap_or_default(),
                        bio: a.get("bio").and_then(Value::as_str).unwrap_or("").to_string(),
                        station_id: a.get("stationId").and_then(Value::as_str).unwrap_or("").to_string(),
                        top_songs: a
                            .get("topSongs")
                            .and_then(Value::as_array)
                            .map(|arr| arr.iter().filter_map(parse_track).collect())
                            .unwrap_or_default(),
                        albums: a
                            .get("albums")
                            .and_then(Value::as_array)
                            .map(|arr| arr.iter().filter_map(|x| parse_card(x, "albums")).collect())
                            .unwrap_or_default(),
                        singles: a
                            .get("singles")
                            .and_then(Value::as_array)
                            .map(|arr| arr.iter().filter_map(|x| parse_card(x, "albums")).collect())
                            .unwrap_or_default(),
                    };
                    let _ = tx.send(UiMsg::ArtistLoaded { gen, artist: detail });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("無法載入藝人頁面：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    /// Key for the lyric timing correction of the current song.
    fn lyrics_offset_key(&self) -> Option<&str> {
        let t = self.snap.now_playing.as_ref()?;
        let id = if t.catalog_id.is_empty() { t.effective_id() } else { &t.catalog_id };
        (!id.is_empty()).then_some(id)
    }

    /// Correction for the current song; positive shows its lyrics earlier.
    pub fn lyrics_offset_ms(&self) -> i64 {
        self.lyrics_offset_key()
            .and_then(|k| self.settings.lyrics_offsets.get(k))
            .copied()
            .unwrap_or(0) as i64
    }

    /// Shifts the lyrics of the current song by `delta_ms`, or clears the correction with `None`.
    pub fn adjust_lyrics_offset(&mut self, delta_ms: Option<i32>) {
        let Some(key) = self.lyrics_offset_key().map(str::to_string) else {
            return;
        };
        let offset = match delta_ms {
            Some(d) => (self.lyrics_offset_ms() as i32 + d).clamp(-10_000, 10_000),
            None => 0,
        };
        if offset == 0 {
            self.settings.lyrics_offsets.remove(&key);
        } else {
            self.settings.lyrics_offsets.insert(key, offset);
        }
        self.manual_lyrics_scroll_until = None;
        self.save_settings();
    }

    pub fn refetch_current_lyrics(&mut self) {
        if let Some(t) = self.snap.now_playing.clone() {
            let sid = t.effective_id().to_string();
            let cid = if !t.catalog_id.is_empty() {
                t.catalog_id
            } else {
                t.id
            };
            let d = if t.duration_ms > 0 {
                t.duration_ms
            } else {
                (self.snap.duration_sec * 1000.0).round() as u64
            };
            self.fetch_lyrics(sid, cid, t.title, t.artist, d);
        }
    }

    pub fn fetch_lyrics(
        &mut self,
        song_id: String,
        catalog_id: String,
        title: String,
        artist: String,
        duration_ms: u64,
    ) {
        self.lyrics_song_id = song_id.clone();
        self.lyrics_source.clear();
        self.translation_source.clear();
        self.lyrics_lines.clear();
        self.lyric_focus_springs.clear();
        self.lyric_blur_springs.clear();
        self.lyrics_scroll_spring.snap(0.0);
        self.lyrics_scroll_initialized = false;
        self.hovered_lyric_idx = None;
        self.lyrics_loading = true;
        self.lyrics_gen += 1;
        let gen = self.lyrics_gen;
        self.clear_blur_lyrics_flag = true;
        let want_translation = self.settings.lyrics_translation;
        self.lyrics_fetched_with_translation = want_translation;
        let want_third_party = self.settings.third_party_lyrics;
        let source_pref = self.lyrics_source_pref;
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            let tx_prog = tx.clone();
            let sid_prog = song_id.clone();
            let final_res = crate::lyrics_ext::resolve_enhanced_lyrics(
                catalog_id,
                title,
                artist,
                duration_ms,
                want_translation,
                want_third_party,
                source_pref,
                move |partial| {
                    let _ = tx_prog.send(UiMsg::LyricsLoaded {
                        gen,
                        is_final: false,
                        song_id: sid_prog.clone(),
                        lines: partial.lines,
                        lyrics_source: partial.lyrics_source,
                        translation_source: partial.translation_source,
                    });
                },
            )
            .await;
            let _ = tx.send(UiMsg::LyricsLoaded {
                gen,
                is_final: true,
                song_id,
                lines: final_res.lines,
                lyrics_source: final_res.lyrics_source,
                translation_source: final_res.translation_source,
            });
        });
    }

    pub fn fetch_song_rating(&mut self, song_id: String, catalog_id: String) {
        self.loved_song_id = song_id.clone();
        self.is_loved = self.loved_ids.contains(&song_id) || self.loved_ids.contains(&catalog_id);
        // Capture the newest local-toggle sequence for this song; if the
        // user toggles while the fetch is in flight, the result is dropped
        // instead of overwriting the optimistic local state.
        let toggle_seq = [&song_id, &catalog_id]
            .iter()
            .filter_map(|k| self.loved_local_seq.get(*k).copied())
            .max()
            .unwrap_or(0);
        let epoch = self.loved_epoch;
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify;
        self.rt.spawn(async move {
            if is_sp {
                let loved = spotify_api::check_saved_track(&song_id).await;
                let _ = tx.send(UiMsg::SongRatingLoaded {
                    song_id,
                    loved,
                    toggle_seq,
                    epoch,
                });
                return;
            }
            let params = if !catalog_id.is_empty() {
                json!({ "catalogId": catalog_id, "id": song_id })
            } else {
                json!({ "id": song_id })
            };
            if let Ok(v) = am_api::rpc_get_song_rating(&params).await {
                let loved = v.get("loved").and_then(Value::as_bool).unwrap_or(false);
                let _ = tx.send(UiMsg::SongRatingLoaded {
                    song_id,
                    loved,
                    toggle_seq,
                    epoch,
                });
            }
        });
    }

    pub fn is_track_loved(&self, track: &AgentTrack) -> bool {
        let is_curr = self.snap.now_playing.as_ref().is_some_and(|np| {
            !track.effective_id().is_empty() && np.effective_id() == track.effective_id()
        });
        if is_curr {
            return self.is_loved;
        }
        (!track.id.is_empty() && self.loved_ids.contains(&track.id))
            || (!track.catalog_id.is_empty() && self.loved_ids.contains(&track.catalog_id))
    }

    pub fn toggle_love_track(&mut self, track: AgentTrack) {
        let next = !self.is_track_loved(&track);
        let song_id = track.id.clone();
        let catalog_id = track.catalog_id.clone();
        let title = track.title.clone();
        self.loved_toggle_counter += 1;
        let toggle_seq = self.loved_toggle_counter;
        let epoch = self.loved_epoch;
        for k in [song_id.clone(), catalog_id.clone(), track.effective_id().to_string()] {
            if !k.is_empty() {
                self.loved_local_seq.insert(k, toggle_seq);
            }
        }
        for k in [&song_id, &catalog_id] {
            if !k.is_empty() {
                if next {
                    self.loved_ids.insert(k.clone());
                } else {
                    self.loved_ids.remove(k);
                }
            }
        }
        let is_curr = self.snap.now_playing.as_ref().is_some_and(|np| {
            !track.effective_id().is_empty() && np.effective_id() == track.effective_id()
        });
        if is_curr {
            self.is_loved = next;
        }
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify || track.kind == "spotify-track";
        self.rt.spawn(async move {
            let res: Result<(), String> = if is_sp {
                spotify_api::set_saved_track(&song_id, next).await
            } else {
                let params = if !catalog_id.is_empty() {
                    json!({ "catalogId": catalog_id, "id": song_id })
                } else {
                    json!({ "id": song_id })
                };
                am_api::rpc_set_song_rating(&params, next).await.map(|_| ())
            };
            match res {
                Ok(_) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: if next {
                            format!("已喜愛「{title}」")
                        } else {
                            format!("已取消喜愛「{title}」")
                        },
                        is_error: false,
                    });
                }
                Err(e) => {
                    // Roll back the optimistic toggle (handler drops this
                    // if a newer toggle has since superseded it).
                    let _ = tx.send(UiMsg::TrackRatingUpdated {
                        song_id,
                        catalog_id,
                        loved: !next,
                        toggle_seq,
                        epoch,
                    });
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("更新喜愛狀態失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    pub fn toggle_love_current(&mut self) {
        if let Some(tr) = self.snap.now_playing.clone() {
            self.toggle_love_track(tr);
        }
    }

    pub fn open_track_menu(&mut self, track: AgentTrack, x: f32, y: f32, origin: TrackOrigin) {
        self.playlist_modal = None;
        self.playlist_menu = None;
        self.track_menu = Some(TrackMenuState {
            track,
            x,
            y,
            show_playlists: false,
            origin,
            opened_at: Instant::now(),
        });
    }

    pub fn open_playlist_menu(&mut self, card: CollectionCard, x: f32, y: f32) {
        self.track_menu = None;
        self.playlist_modal = None;
        self.playlist_menu = Some(PlaylistMenuState {
            card,
            x,
            y,
            opened_at: Instant::now(),
        });
    }

    /// The library entry of the playlist on the detail page.
    pub fn detail_playlist(&self) -> Option<&CollectionCard> {
        let detail = self.detail.as_ref()?;
        if !detail.col_type.contains("playlist") {
            return None;
        }
        self.playlists.iter().find(|c| c.id == detail.id)
    }

    pub fn open_playlist_modal(&mut self, kind: PlaylistModalKind) {
        self.track_menu = None;
        self.playlist_menu = None;
        self.new_playlist_input.clear();
        self.input_all_selected = false;
        self.focused_input = InputField::NewPlaylistName;
        match &kind {
            PlaylistModalKind::Create { .. } => {}
            PlaylistModalKind::Rename(card) => {
                self.new_playlist_input = card.name.clone();
                self.input_all_selected = true;
            }
            // No text field, so Enter cannot delete by accident.
            PlaylistModalKind::Delete(_) => self.focused_input = InputField::None,
        }
        self.playlist_modal = Some(PlaylistModal {
            kind,
            opened_at: Instant::now(),
        });
    }

    pub fn close_playlist_modal(&mut self) {
        self.playlist_modal = None;
        if self.focused_input == InputField::NewPlaylistName {
            self.focused_input = InputField::None;
        }
    }

    pub fn submit_playlist_modal(&mut self) {
        match self.playlist_modal.as_ref().map(|m| m.kind.clone()) {
            Some(PlaylistModalKind::Create { .. }) => self.submit_create_playlist(),
            Some(PlaylistModalKind::Rename(card)) => {
                let name = self.new_playlist_input.trim().to_string();
                if name.is_empty() {
                    self.show_error("請輸入播放列表名稱");
                    return;
                }
                self.close_playlist_modal();
                if name != card.name {
                    self.change_playlist(card, PlaylistChange::Renamed(name), String::new());
                }
            }
            Some(PlaylistModalKind::Delete(card)) => {
                self.close_playlist_modal();
                self.change_playlist(card, PlaylistChange::Deleted, String::new());
            }
            None => {}
        }
    }

    pub fn remove_track_from_playlist(&mut self, card: CollectionCard, track: AgentTrack) {
        self.track_menu = None;
        self.change_playlist(card, PlaylistChange::TrackRemoved(track.id), track.title);
    }

    /// Changes a playlist on the service, then in the app once the service accepted it.
    fn change_playlist(&mut self, card: CollectionCard, change: PlaylistChange, track_title: String) {
        let tx = self.tx.clone();
        let platform = self.active_platform;
        self.rt.spawn(async move {
            let id = card.id.as_str();
            let is_sp = platform == ActivePlatform::Spotify;
            let res = match (&change, is_sp) {
                (PlaylistChange::Renamed(name), true) => spotify_api::rename_playlist(id, name).await,
                (PlaylistChange::Renamed(name), false) => am_api::rename_playlist(id, name).await,
                (PlaylistChange::Deleted, true) => spotify_api::delete_playlist(id).await,
                (PlaylistChange::Deleted, false) => am_api::delete_playlist(id).await,
                (PlaylistChange::TrackRemoved(t), true) => {
                    spotify_api::remove_track_from_playlist(id, t).await
                }
                (PlaylistChange::TrackRemoved(t), false) => {
                    am_api::remove_track_from_playlist(id, t).await
                }
            };
            let (text, is_error) = match (&res, &change) {
                (Ok(()), PlaylistChange::Renamed(name)) => {
                    (format!("已重新命名為「{name}」"), false)
                }
                (Ok(()), PlaylistChange::Deleted) if card.can_edit => {
                    (format!("已刪除「{}」", card.name), false)
                }
                (Ok(()), PlaylistChange::Deleted) => {
                    (format!("已從資料庫移除「{}」", card.name), false)
                }
                (Ok(()), PlaylistChange::TrackRemoved(_)) => {
                    (format!("已移除「{track_title}」"), false)
                }
                (Err(e), PlaylistChange::Renamed(_)) => (format!("無法重新命名：{e}"), true),
                (Err(e), PlaylistChange::Deleted) => (format!("無法刪除播放列表：{e}"), true),
                (Err(e), PlaylistChange::TrackRemoved(_)) => (format!("無法移除歌曲：{e}"), true),
            };
            if res.is_ok() {
                let _ = tx.send(UiMsg::PlaylistChanged { platform, id: card.id, change });
            }
            let _ = tx.send(UiMsg::Toast { text, is_error });
        });
    }

    pub(super) fn apply_playlist_change(
        &mut self,
        platform: ActivePlatform,
        id: &str,
        change: PlaylistChange,
    ) {
        let on_screen = platform == self.active_platform;
        let list = match platform {
            _ if on_screen => &mut self.playlists,
            ActivePlatform::AppleMusic => &mut self.apple_cache.playlists,
            ActivePlatform::Spotify => &mut self.spotify_cache.playlists,
        };
        let detail = self
            .detail
            .as_mut()
            .filter(|d| on_screen && d.id == id && d.col_type.contains("playlist"));
        match change {
            PlaylistChange::Renamed(name) => {
                for card in list.iter_mut().filter(|c| c.id == id) {
                    card.name = name.clone();
                }
                if let Some(d) = detail {
                    d.name = name;
                }
            }
            PlaylistChange::Deleted => {
                list.retain(|c| c.id != id);
                if detail.is_some() && self.active_view == ActiveView::Detail {
                    if self.nav_history.is_empty() {
                        self.navigate_to(ActiveView::Home);
                    } else {
                        self.navigate_back();
                    }
                }
            }
            PlaylistChange::TrackRemoved(track_id) => {
                let Some(d) = detail else {
                    return;
                };
                let old_count = format!("{} 首歌曲", d.tracks.len());
                Arc::make_mut(&mut d.tracks).retain(|t| t.id != track_id);
                let count = format!("{} 首歌曲", d.tracks.len());
                if d.subtitle == old_count {
                    d.subtitle = count.clone();
                }
                for card in list.iter_mut().filter(|c| c.id == id && c.subtitle == old_count) {
                    card.subtitle = count.clone();
                }
            }
        }
    }

    fn show_error(&mut self, text: &str) {
        let now = Instant::now();
        self.toast = Some((text.to_string(), true, now, now + Duration::from_secs(3)));
    }

    pub fn add_track_to_playlist(
        &mut self,
        playlist_id: String,
        playlist_name: String,
        track: AgentTrack,
    ) {
        self.track_menu = None;
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify || track.kind == "spotify-track";
        let title = track.title.clone();
        let cid = track.catalog_id.clone();
        let tid = track.id.clone();
        let kind = track.kind.clone();
        self.rt.spawn(async move {
            let res: Result<(), String> = if is_sp {
                spotify_api::add_track_to_playlist(&playlist_id, &tid).await
            } else {
                let params = json!({
                    "playlistId": playlist_id,
                    "catalogId": cid,
                    "id": tid,
                    "type": kind,
                });
                am_api::rpc_add_to_playlist(&params).await.map(|_| ())
            };
            match res {
                Ok(_) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("已將「{title}」加入「{playlist_name}」"),
                        is_error: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("加入歌單失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    pub fn submit_create_playlist(&mut self) {
        let name = self.new_playlist_input.trim().to_string();
        if name.is_empty() {
            self.show_error("請輸入播放列表名稱");
            return;
        }
        let pending = match self.playlist_modal.take().map(|m| m.kind) {
            Some(PlaylistModalKind::Create { pending_track }) => pending_track,
            _ => None,
        };
        self.new_playlist_input.clear();
        self.focused_input = InputField::None;
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify;
        self.rt.spawn(async move {
            if is_sp {
                match spotify_api::create_playlist(&name, pending.as_ref().map(|t| t.id.as_str())).await {
                    Ok(card_opt) => {
                        if let Some(card) = card_opt {
                            let _ = tx.send(UiMsg::PlaylistCreated {
                                platform: ActivePlatform::Spotify,
                                card,
                            });
                        }
                        let msg = if let Some(ref tr) = pending {
                            format!("已建立 Spotify 歌單「{name}」並加入「{}」", tr.title)
                        } else {
                            format!("已建立 Spotify 歌單「{name}」")
                        };
                        let _ = tx.send(UiMsg::Toast { text: msg, is_error: false });
                    }
                    Err(e) => {
                        let _ = tx.send(UiMsg::Toast {
                            text: format!("建立 Spotify 歌單失敗：{e}"),
                            is_error: true,
                        });
                    }
                }
                return;
            }
            let mut params = json!({ "name": name });
            if let Some(ref tr) = pending {
                params["trackId"] = json!(tr.id);
                params["catalogId"] = json!(tr.catalog_id);
                params["trackType"] = json!(tr.kind);
            }
            match am_api::rpc_create_playlist(&params).await {
                Ok(v) => {
                    if let Some(card) = v
                        .get("playlist")
                        .and_then(|p| parse_card(p, "library-playlists"))
                        .map(|card| CollectionCard { can_edit: true, ..card })
                    {
                        let _ = tx.send(UiMsg::PlaylistCreated {
                            platform: ActivePlatform::AppleMusic,
                            card,
                        });
                    }
                    let msg = if let Some(ref tr) = pending {
                        format!("已建立「{name}」並加入「{}」", tr.title)
                    } else {
                        format!("已建立播放列表「{name}」")
                    };
                    let _ = tx.send(UiMsg::Toast {
                        text: msg,
                        is_error: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("建立播放列表失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    pub fn add_to_library(
        &mut self,
        col_type: String,
        id: String,
        catalog_id: String,
        label: String,
    ) {
        self.track_menu = None;
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify || col_type.starts_with("spotify-");
        self.rt.spawn(async move {
            let res: Result<(), String> = if is_sp {
                spotify_api::add_to_library(&col_type, &id).await
            } else {
                let params = json!({
                    "type": col_type,
                    "id": id,
                    "catalogId": catalog_id,
                });
                am_api::rpc_add_to_library(&params).await.map(|_| ())
            };
            match res {
                Ok(_) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("已將「{label}」加入資料庫"),
                        is_error: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("加入資料庫失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    pub fn queue_track_action(&mut self, track: AgentTrack, play_next: bool) {
        self.track_menu = None;
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify || track.kind == "spotify-track";
        let title = track.title.clone();
        self.rt.spawn(async move {
            let res = if is_sp {
                spotify_api::queue_track(&track, play_next).await
            } else {
                tokio::task::spawn_blocking(move || am_agent::queue_track(track, play_next))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                    .map(|_| play_next)
            };
            match res {
                Ok(is_next) => {
                    let _ = tx.send(UiMsg::Toast {
                        // Spotify cannot insert next while it plays an album or
                        // playlist by itself, so don't claim play-next there.
                        text: if is_next {
                            format!("已將「{title}」排入下一首播放")
                        } else if play_next {
                            format!("已將「{title}」加入待播清單（Spotify 目前無法插隊至下一首）")
                        } else {
                            format!("已將「{title}」加入待播清單末尾")
                        },
                        is_error: false,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("加入待播清單失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    pub fn start_track_radio(&mut self, track: AgentTrack) {
        self.track_menu = None;
        let now = Instant::now();
        self.toast = Some((
            format!("正在建立「{}」相似歌曲電台…", track.title),
            false,
            now,
            now + Duration::from_secs(3),
        ));
        let tx = self.tx.clone();
        let is_sp = self.active_platform == ActivePlatform::Spotify || track.kind == "spotify-track";
        let platform = if is_sp {
            ActivePlatform::Spotify
        } else {
            ActivePlatform::AppleMusic
        };
        let tid = track.id.clone();
        let cid = track.catalog_id.clone();
        self.rt.spawn(async move {
            let res: Result<(String, Vec<AgentTrack>), String> = if is_sp {
                spotify_api::fetch_track_radio(&tid).await
            } else {
                am_api::resolve_track_station(&cid, &tid)
                    .await
                    .map(|(_, name, trs)| (name, trs))
            };
            match res {
                Ok((name, tracks)) if !tracks.is_empty() => {
                    let _ = tx.send(UiMsg::RadioTracksReady {
                        platform,
                        name,
                        tracks,
                    });
                }
                Ok(_) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: "此歌曲暫時無法建立相似電台".to_string(),
                        is_error: true,
                    });
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::Toast {
                        text: format!("建立電台失敗：{e}"),
                        is_error: true,
                    });
                }
            }
        });
    }

    pub fn set_volume(&mut self, volume: f64) {
        let volume = volume.clamp(0.0, 1.0);
        self.snap.volume = volume;
        self.settings.volume = volume;
        self.send_control("volume", Some(volume));
    }

    pub fn toggle_mute(&mut self) {
        if self.snap.volume > 0.01 {
            self.pre_mute_volume = self.snap.volume;
            self.snap.volume = 0.0;
            self.settings.volume = 0.0;
            self.save_settings();
            self.send_control("volume", Some(0.0));
        } else {
            let v = self.pre_mute_volume.max(0.35);
            self.snap.volume = v;
            self.settings.volume = v;
            self.save_settings();
            self.send_control("volume", Some(v));
        }
    }

    pub fn set_audio_quality(&mut self, quality: String) {
        self.settings.audio_quality = quality.clone();
        am_agent::set_audio_quality(&quality);
        self.save_settings();
        let label = match quality.as_str() {
            "aac" => "高品質 AAC（256kbps）",
            "lossless" => "無損 ALAC（最高 24-bit/48kHz）",
            "atmos" => "空間音訊／杜比全景聲",
            _ => "高解析度無損（最高 24-bit/192kHz）",
        };
        let now = Instant::now();
        self.toast = Some((
            format!("Apple Music 音質已設為「{label}」（將於下首或重播生效）"),
            false,
            now,
            now + Duration::from_secs(3),
        ));
    }

    pub fn set_spotify_audio_quality(&mut self, quality: String) {
        self.settings.spotify_audio_quality = quality.clone();
        self.save_settings();
        let label = match quality.as_str() {
            "very-high" => "極高（Ogg 320 kbps）",
            "high" => "高（Ogg 160 kbps）",
            "normal" => "標準（Ogg 96 kbps）",
            _ => "無損 FLAC（24-bit/44.1kHz）",
        };
        let restart = matches!(
            self.soloist_status,
            SoloistStatus::Reconnecting(_)
                | SoloistStatus::Ready
                | SoloistStatus::Starting
                | SoloistStatus::WaitingPair
        );
        if restart {
            self.stop_soloist();
        }
        spotify_soloist::set_preferred_quality(&quality);
        if restart {
            self.start_soloist();
        }
        let now = Instant::now();
        self.toast = Some((
            if restart {
                format!("Spotify 音質已設為「{label}」，正在重新連線…")
            } else {
                format!("Spotify 音質已設為「{label}」")
            },
            false,
            now,
            now + Duration::from_secs(4),
        ));
    }

    pub fn sync_discord_rpc(&mut self, force: bool) {
        if !self.settings.discord_rpc {
            if !self.last_rpc_key.is_empty() {
                self.last_rpc_key.clear();
                self.rpc.update(DiscordActivityPayload {
                    enabled: false,
                    client_id: DEFAULT_DISCORD_APP_ID.to_string(),
                    playing: false,
                    title: String::new(),
                    artist: String::new(),
                    album: String::new(),
                    artwork_url: String::new(),
                    position_sec: 0.0,
                    duration_sec: 0.0,
                });
            }
            return;
        }
        let Some(ref tr) = self.snap.now_playing else {
            if !self.last_rpc_key.is_empty() {
                self.last_rpc_key.clear();
                self.rpc.update(DiscordActivityPayload {
                    enabled: false,
                    client_id: DEFAULT_DISCORD_APP_ID.to_string(),
                    playing: false,
                    title: String::new(),
                    artist: String::new(),
                    album: String::new(),
                    artwork_url: String::new(),
                    position_sec: 0.0,
                    duration_sec: 0.0,
                });
            }
            return;
        };
        let key = format!("{}|{}", tr.effective_id(), self.snap.playing);
        let pos = self.smooth_position_sec();
        let now = Instant::now();
        let pos_jumped = (pos - self.last_rpc_pos).abs() > 3.0;
        let stale = self
            .last_rpc_at
            .map(|t| now.duration_since(t) > Duration::from_secs(12))
            .unwrap_or(true);
        if !force && key == self.last_rpc_key && !pos_jumped && !stale {
            return;
        }
        self.last_rpc_key = key;
        self.last_rpc_pos = pos;
        self.last_rpc_at = Some(now);
        self.rpc.update(DiscordActivityPayload {
            enabled: true,
            client_id: DEFAULT_DISCORD_APP_ID.to_string(),
            title: tr.title.clone(),
            artist: tr.artist.clone(),
            album: tr.album.clone(),
            artwork_url: tr.artwork.clone(),
            duration_sec: self.snap.duration_sec,
            position_sec: pos,
            playing: self.snap.playing,
        });
    }

    pub fn init_smtc(&mut self, hwnd: windows::Win32::Foundation::HWND, wake_msg: u32) {
        self.smtc = crate::smtc::SmtcBridge::new(hwnd, wake_msg, self.tx.clone());
        self.sync_smtc(true);
    }

    pub fn shutdown_smtc(&mut self) {
        if let Some(mut bridge) = self.smtc.take() {
            bridge.clear();
        }
    }

    pub fn sync_smtc(&mut self, force: bool) {
        let Some(mut smtc) = self.smtc.take() else {
            return;
        };
        let mut chosen = self.active_platform;
        let (meta, playing, pos_sec, dur_sec, shuffle, repeat_mode) = if self.snap.playing {
            let m = self.snap.now_playing.as_ref().map(|tr| crate::smtc::SmtcMetadata {
                track_id: tr.effective_id().to_string(),
                title: tr.title.clone(),
                artist: tr.artist.clone(),
                album: tr.album.clone(),
                artwork_url: tr.artwork.clone(),
            });
            (
                m,
                true,
                self.smooth_position_sec(),
                self.snap.duration_sec,
                self.snap.shuffle_mode > 0,
                self.snap.repeat_mode,
            )
        } else if self.active_platform == ActivePlatform::AppleMusic
            && spotify_soloist::is_ready()
        {
            let sp = spotify_soloist::get_live_playback();
            if sp.playing {
                chosen = ActivePlatform::Spotify;
                let m = sp.now_playing.as_ref().map(|tr| crate::smtc::SmtcMetadata {
                    track_id: format!("sp:{}", tr.effective_id()),
                    title: tr.title.clone(),
                    artist: tr.artist.clone(),
                    album: tr.album.clone(),
                    artwork_url: tr.artwork.clone(),
                });
                (m, true, sp.position_sec, sp.duration_sec, sp.shuffle, sp.repeat_mode)
            } else {
                let m = self.snap.now_playing.as_ref().map(|tr| crate::smtc::SmtcMetadata {
                    track_id: tr.effective_id().to_string(),
                    title: tr.title.clone(),
                    artist: tr.artist.clone(),
                    album: tr.album.clone(),
                    artwork_url: tr.artwork.clone(),
                });
                (
                    m,
                    false,
                    self.smooth_position_sec(),
                    self.snap.duration_sec,
                    self.snap.shuffle_mode > 0,
                    self.snap.repeat_mode,
                )
            }
        } else if self.active_platform == ActivePlatform::Spotify {
            let am = am_agent::get_snapshot();
            if am.playing {
                chosen = ActivePlatform::AppleMusic;
                let m = am.now_playing.as_ref().map(|tr| crate::smtc::SmtcMetadata {
                    track_id: tr.effective_id().to_string(),
                    title: tr.title.clone(),
                    artist: tr.artist.clone(),
                    album: tr.album.clone(),
                    artwork_url: tr.artwork.clone(),
                });
                (
                    m,
                    true,
                    am.position_sec,
                    am.duration_sec,
                    am.shuffle_mode > 0,
                    am.repeat_mode,
                )
            } else {
                let m = self.snap.now_playing.as_ref().map(|tr| crate::smtc::SmtcMetadata {
                    track_id: format!("sp:{}", tr.effective_id()),
                    title: tr.title.clone(),
                    artist: tr.artist.clone(),
                    album: tr.album.clone(),
                    artwork_url: tr.artwork.clone(),
                });
                (
                    m,
                    false,
                    self.smooth_position_sec(),
                    self.snap.duration_sec,
                    self.snap.shuffle_mode > 0,
                    self.snap.repeat_mode,
                )
            }
        } else {
            let m = self.snap.now_playing.as_ref().map(|tr| crate::smtc::SmtcMetadata {
                track_id: tr.effective_id().to_string(),
                title: tr.title.clone(),
                artist: tr.artist.clone(),
                album: tr.album.clone(),
                artwork_url: tr.artwork.clone(),
            });
            (
                m,
                false,
                self.smooth_position_sec(),
                self.snap.duration_sec,
                self.snap.shuffle_mode > 0,
                self.snap.repeat_mode,
            )
        };

        self.smtc_platform = chosen;
        smtc.sync(
            meta.as_ref(),
            playing,
            pos_sec,
            dur_sec,
            shuffle,
            repeat_mode,
            force,
        );
        self.smtc = Some(smtc);
    }

    pub fn handle_smtc_command(&mut self, cmd: crate::smtc::SmtcCommand) {
        let (action, value) = match cmd {
            crate::smtc::SmtcCommand::Play => ("play", None),
            crate::smtc::SmtcCommand::Pause => ("pause", None),
            crate::smtc::SmtcCommand::Next => ("next", None),
            crate::smtc::SmtcCommand::Prev => ("prev", None),
            crate::smtc::SmtcCommand::Seek(sec) => ("seek", Some(sec)),
            crate::smtc::SmtcCommand::SetShuffle(on) => ("shuffle", Some(if on { 1.0 } else { 0.0 })),
            crate::smtc::SmtcCommand::SetRepeat(mode) => ("repeat", Some(mode as f64)),
        };
        if self.smtc_platform == self.active_platform {
            self.send_control(action, value);
        } else {
            match self.smtc_platform {
                ActivePlatform::Spotify => {
                    let _ = self.playback_cmd_tx.send(PlaybackCmd::SpotifyControl {
                        action: action.to_string(),
                        value,
                        starting_play: action == "play",
                    });
                }
                ActivePlatform::AppleMusic => {
                    let _ = self.playback_cmd_tx.send(PlaybackCmd::AppleControl {
                        action: action.to_string(),
                        value,
                    });
                }
            }
        }
        self.sync_smtc(true);
    }

    pub fn fonts_cache_dir() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let dir = base.join("Nyx").join("fonts");
        let _ = fs::create_dir_all(&dir);
        dir
    }

    /// Downloads & disk-caches Google Fonts TTFs for the selected CJK / Latin presets
    /// into `%LOCALAPPDATA%\Nyx\fonts\` and hot-reloads DirectWrite with zero restart!
    pub fn ensure_fonts_for_settings(&self, notify_toast: bool) {
        let mut wanted: Vec<(&'static str, &'static str)> = Vec::new();
        match self.settings.english_font.as_str() {
            "plus-jakarta" => wanted.push((
                "PlusJakartaSans-VF.ttf",
                "https://raw.githubusercontent.com/google/fonts/main/ofl/plusjakartasans/PlusJakartaSans%5Bwght%5D.ttf",
            )),
            "inter" => wanted.push((
                "Inter-VF.ttf",
                "https://raw.githubusercontent.com/google/fonts/main/ofl/inter/Inter%5Bopsz%2Cwght%5D.ttf",
            )),
            _ => {}
        }
        if self.settings.font_family == "zen-maru" {
            wanted.push((
                "ZenMaruGothic-Regular.ttf",
                "https://raw.githubusercontent.com/google/fonts/main/ofl/zenmarugothic/ZenMaruGothic-Regular.ttf",
            ));
            wanted.push((
                "ZenMaruGothic-Medium.ttf",
                "https://raw.githubusercontent.com/google/fonts/main/ofl/zenmarugothic/ZenMaruGothic-Medium.ttf",
            ));
            wanted.push((
                "ZenMaruGothic-Bold.ttf",
                "https://raw.githubusercontent.com/google/fonts/main/ofl/zenmarugothic/ZenMaruGothic-Bold.ttf",
            ));
        }

        let dir = Self::fonts_cache_dir();
        let missing: Vec<(&'static str, &'static str)> = wanted
            .into_iter()
            .filter(|(name, _)| {
                !fs::metadata(dir.join(name))
                    .map(|m| m.len() > 4096)
                    .unwrap_or(false)
            })
            .collect();
        if missing.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        if notify_toast {
            let _ = tx.send(UiMsg::Toast {
                text: "正在下載並套用字體…".to_string(),
                is_error: false,
            });
        }
        self.rt.spawn(async move {
            let client = reqwest::Client::builder()
                .timeout(Duration::from_secs(25))
                .build()
                .unwrap_or_default();
            let mut any_ok = false;
            for (name, url) in missing {
                let dst = dir.join(name);
                let tmp = dir.join(format!("{name}.tmp"));
                if let Ok(resp) = client.get(url).send().await {
                    if resp.status().is_success() {
                        if let Ok(bytes) = resp.bytes().await {
                            if bytes.len() > 4096 && fs::write(&tmp, &bytes).is_ok() {
                                let _ = fs::rename(&tmp, &dst);
                                any_ok = true;
                            }
                        }
                    }
                }
            }
            if any_ok {
                let _ = tx.send(UiMsg::FontsReady);
                if notify_toast {
                    let _ = tx.send(UiMsg::Toast {
                        text: "字體已套用".to_string(),
                        is_error: false,
                    });
                }
            }
        });
    }
}
