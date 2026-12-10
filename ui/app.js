const invoke = window.__TAURI__.core.invoke;
const listen = window.__TAURI__.event.listen;
const appWindow = window.__TAURI__.window.getCurrentWindow();
const t = (key, vars) => (window.NYX_I18N ? window.NYX_I18N.t(key, vars) : key);

const pendingRpcs = new Map();
let rpcSeq = 0;
let lastTimeoutToastAt = 0;

async function reloadEngine() {
  try {
    engineState = { ...engineState, ready: false };
    if (el.authDot) el.authDot.classList.remove("ok");
    if (el.authLabel) el.authLabel.textContent = t("set.auth.connecting");
    showToast(t("toast.reloadingEngine"));
    await invoke("reload_engine");
  } catch (err) {
    showToast((err && err.message) || t("toast.actionFailed"), true);
  }
}

function rpc(method, params = {}) {
  const id = String(++rpcSeq);
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      pendingRpcs.delete(id);
      const now = Date.now();
      if (now - lastTimeoutToastAt > 8000) {
        lastTimeoutToastAt = now;
        showToast(t("toast.engineTimeout"), true, {
          label: t("toast.reloadNow"),
          onClick: () => reloadEngine(),
        });
      }
      reject(new Error(`RPC timeout: ${method}`));
    }, 15000);
    pendingRpcs.set(id, { resolve, reject, timer });
    invoke("engine_rpc", { id, method, params }).catch((err) => {
      clearTimeout(timer);
      pendingRpcs.delete(id);
      reject(err);
    });
  });
}

listen("engine-rpc-result", (event) => {
  const { id, data } = event.payload || {};
  const entry = pendingRpcs.get(id);
  if (!entry) return;
  clearTimeout(entry.timer);
  pendingRpcs.delete(id);
  if (data && data.ok === false) {
    entry.reject(new Error(data.error || "Unknown error"));
  } else {
    entry.resolve(data || {});
  }
});

// Settings State
const DEFAULT_SETTINGS = {
  language: "zh-TW",
  theme: "dark",
  animPreset: "hybrid",
  miniTheme: "default",
  miniShape: "default",
  miniOpacity: 40,
  displayName: "",
  avatarUrl: "",
  fontFamily: "default",
  customFont: "",
  englishFont: "plus-jakarta",
  customEnglishFont: "",
  fontWeight: "400",
  fluidGlow: true,
  artworkAccent: true,
  customAccent: "#4f46e5",
  cardMotion: true,
  karaokeLyrics: true,
  lyricsBlur: true,
  lyricsAlign: "left",
  miniOnTop: true,
  miniLyrics: true,
  closeToTray: true,
  discordRpc: true,
  discordClientId: "",
  autoCheckUpdate: true,
  lyricsSize: 26,
  blurStrength: 95,
};

const FONT_STACKS = {
  default: '"Segoe UI Variable Text", "Segoe UI Variable Display", "Microsoft JhengHei UI", "Noto Sans TC", system-ui, sans-serif',
  jhenghei: '"Microsoft JhengHei UI", "Microsoft JhengHei", "Segoe UI", sans-serif',
  yahei: '"Microsoft YaHei UI", "Microsoft YaHei", "Segoe UI", sans-serif',
  kaiti: '"DFKai-SB", "BiauKai", "KaiTi", "STKaiti", serif',
  mingliu: '"PMingLiU", "MingLiU", "SimSun", serif',
};

const ENGLISH_FONT_MAP = {
  inter: { family: '"Inter"', gf: "Inter:wght@400;500;600;700;800" },
  "plus-jakarta": { family: '"Plus Jakarta Sans"', gf: "Plus+Jakarta+Sans:wght@400;500;600;700;800" },
  "dm-sans": { family: '"DM Sans"', gf: "DM+Sans:wght@400;500;600;700" },
  outfit: { family: '"Outfit"', gf: "Outfit:wght@400;500;600;700" },
  poppins: { family: '"Poppins"', gf: "Poppins:wght@400;500;600;700" },
  bahnschrift: { family: '"Bahnschrift"' },
  playfair: { family: '"Playfair Display"', gf: "Playfair+Display:wght@500;600;700" },
  georgia: { family: '"Georgia"' },
  jetbrains: { family: '"JetBrains Mono"', gf: "JetBrains+Mono:wght@400;500;600;700" },
};
const loadedWebFonts = new Set();

function loadGoogleFontCss(cacheKey, gfParam) {
  if (!gfParam || loadedWebFonts.has(cacheKey)) return;
  loadedWebFonts.add(cacheKey);
  const link = document.createElement("link");
  link.rel = "stylesheet";
  link.href = `https://fonts.googleapis.com/css2?family=${gfParam}&display=swap`;
  document.head.appendChild(link);
}

function ensureEnglishWebFont(key) {
  const spec = ENGLISH_FONT_MAP[key];
  if (!spec || !spec.gf) return;
  loadGoogleFontCss(`en:${key}`, spec.gf);
}

function resolveCjkFontStack(fontFamily, customFont, lang) {
  const baseSys = lang === "zh-CN"
    ? '"Segoe UI Variable Text", "Microsoft YaHei UI", system-ui, sans-serif'
    : lang === "ja"
      ? '"Segoe UI Variable Text", "Yu Gothic UI", "Meiryo", system-ui, sans-serif'
      : FONT_STACKS.default;

  if (fontFamily === "custom" && customFont && customFont.trim()) {
    const safeName = customFont.trim().replaceAll('"', "");
    return `"${safeName}", ${baseSys}`;
  }
  if (fontFamily === "noto-sans") {
    const gf = lang === "zh-CN" ? "Noto+Sans+SC:wght@400;500;600;700" : lang === "ja" ? "Noto+Sans+JP:wght@400;500;600;700" : "Noto+Sans+TC:wght@400;500;600;700";
    const fam = lang === "zh-CN" ? '"Noto Sans SC"' : lang === "ja" ? '"Noto Sans JP"' : '"Noto Sans TC"';
    loadGoogleFontCss(`cjk:noto-sans:${lang}`, gf);
    return `${fam}, "Noto Sans TC", "Microsoft JhengHei UI", sans-serif`;
  }
  if (fontFamily === "noto-serif") {
    const gf = lang === "zh-CN" ? "Noto+Serif+SC:wght@400;500;600;700" : lang === "ja" ? "Noto+Serif+JP:wght@400;500;600;700" : "Noto+Serif+TC:wght@400;500;600;700";
    const fam = lang === "zh-CN" ? '"Noto Serif SC"' : lang === "ja" ? '"Noto Serif JP"' : '"Noto Serif TC"';
    loadGoogleFontCss(`cjk:noto-serif:${lang}`, gf);
    return `${fam}, "Noto Serif TC", Georgia, serif`;
  }
  if (fontFamily === "lxgw-wenkai") {
    loadGoogleFontCss("cjk:lxgw", "LXGW+WenKai+TC:wght@400;700");
    return `"LXGW WenKai TC", "KaiTi", serif`;
  }
  if (fontFamily === "chocolate-sans") {
    loadGoogleFontCss("cjk:chocolate", "Chocolate+Classical+Sans");
    return `"Chocolate Classical Sans", "Noto Sans TC", sans-serif`;
  }
  if (fontFamily === "cactus-serif") {
    loadGoogleFontCss("cjk:cactus", "Cactus+Classical+Serif");
    return `"Cactus Classical Serif", "Noto Serif TC", serif`;
  }
  if (fontFamily === "zen-maru") {
    loadGoogleFontCss("cjk:zen-maru", "Zen+Maru+Gothic:wght@400;500;700");
    return `"Zen Maru Gothic", "Noto Sans TC", "Microsoft JhengHei UI", sans-serif`;
  }
  if (FONT_STACKS[fontFamily]) {
    return fontFamily === "default" ? baseSys : FONT_STACKS[fontFamily];
  }
  return baseSys;
}

function loadSettings() {
  try {
    const raw = localStorage.getItem("am_custom_settings");
    return raw ? { ...DEFAULT_SETTINGS, ...JSON.parse(raw) } : { ...DEFAULT_SETTINGS };
  } catch {
    return { ...DEFAULT_SETTINGS };
  }
}

let settings = loadSettings();

function saveSettings() {
  try {
    localStorage.setItem("am_custom_settings", JSON.stringify(settings));
  } catch (_) {}
}

// Color utilities for Artwork Accent
function hexToRgb(hex) {
  const clean = String(hex || "").replace("#", "");
  if (clean.length !== 6) return null;
  const num = parseInt(clean, 16);
  if (Number.isNaN(num)) return null;
  return { r: (num >> 16) & 255, g: (num >> 8) & 255, b: num & 255 };
}

function boostAccentColor(hex) {
  const rgb = hexToRgb(hex);
  if (!rgb) return null;
  // Lift dark artwork bgColors so accent buttons & highlights remain vivid
  const r = rgb.r / 255;
  const g = rgb.g / 255;
  const b = rgb.b / 255;
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  let h = 0;
  let s = 0;
  let l = (max + min) / 2;
  if (max !== min) {
    const d = max - min;
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    if (max === r) h = (g - b) / d + (g < b ? 6 : 0);
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
    h /= 6;
  }
  if (s < 0.15) return null; // Avoid muddy grey accents
  const isLight = settings.theme === "light";
  s = Math.min(0.92, Math.max(0.58, s));
  l = isLight ? Math.min(0.44, Math.max(0.32, l)) : Math.min(0.66, Math.max(0.54, l));

  const hue2rgb = (p, q, t) => {
    if (t < 0) t += 1;
    if (t > 1) t -= 1;
    if (t < 1 / 6) return p + (q - p) * 6 * t;
    if (t < 1 / 2) return q;
    if (t < 2 / 3) return p + (q - p) * (2 / 3 - t) * 6;
    return p;
  };
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s;
  const p = 2 * l - q;
  const nr = Math.round(hue2rgb(p, q, h + 1 / 3) * 255);
  const ng = Math.round(hue2rgb(p, q, h) * 255);
  const nb = Math.round(hue2rgb(p, q, h - 1 / 3) * 255);
  return { nr, ng, nb };
}

let latestArtworkBgColor = "";
let lastAppliedTheme = "";
let lastAppliedLang = "";
let lastDiscordSettingKey = "";
let lastAppliedCloseToTray = null;

function nyxRelLum(r, g, b) {
  const lin = (c) => {
    const x = c / 255;
    return x <= 0.04045 ? x / 12.92 : Math.pow((x + 0.055) / 1.055, 2.4);
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

function nyxContrast(rgbA, rgbB) {
  const l1 = nyxRelLum(rgbA[0], rgbA[1], rgbA[2]);
  const l2 = nyxRelLum(rgbB[0], rgbB[1], rgbB[2]);
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

function tuneRgbForContrast(rgb, targetBg, minRatio, lighten) {
  let r = rgb.r;
  let g = rgb.g;
  let b = rgb.b;
  for (let i = 0; i < 24; i++) {
    if (nyxContrast([r, g, b], targetBg) >= minRatio) break;
    if (lighten) {
      r = Math.min(255, Math.round(r + (255 - r) * 0.14));
      g = Math.min(255, Math.round(g + (255 - g) * 0.14));
      b = Math.min(255, Math.round(b + (255 - b) * 0.14));
    } else {
      r = Math.max(0, Math.round(r * 0.86));
      g = Math.max(0, Math.round(g * 0.86));
      b = Math.max(0, Math.round(b * 0.86));
    }
  }
  return { r, g, b };
}

function applyAccentColor() {
  const isLight = settings.theme === "light";
  const boosted = settings.artworkAccent ? boostAccentColor(latestArtworkBgColor) : null;
  let baseRgb = null;
  if (boosted) {
    baseRgb = { r: boosted.nr, g: boosted.ng, b: boosted.nb };
  } else {
    const fallbackHex = isLight ? "#4338ca" : "#818cf8";
    const chosenHex = !settings.artworkAccent && settings.customAccent ? settings.customAccent : fallbackHex;
    baseRgb = hexToRgb(chosenHex) || hexToRgb(fallbackHex);
  }
  if (!baseRgb) return;
  const solid = tuneRgbForContrast(baseRgb, [255, 255, 255], 4.6, false);
  const ink = isLight
    ? tuneRgbForContrast(baseRgb, [238, 241, 248], 5.0, false)
    : tuneRgbForContrast(baseRgb, [30, 32, 44], 4.8, true);
  document.documentElement.style.setProperty("--accent", `rgb(${ink.r}, ${ink.g}, ${ink.b})`);
  document.documentElement.style.setProperty("--accent-ink", `rgb(${ink.r}, ${ink.g}, ${ink.b})`);
  document.documentElement.style.setProperty("--accent-solid", `rgb(${solid.r}, ${solid.g}, ${solid.b})`);
  document.documentElement.style.setProperty("--accent-soft", `rgba(${solid.r}, ${solid.g}, ${solid.b}, ${isLight ? 0.14 : 0.22})`);
  document.documentElement.style.setProperty("--accent-glow", `rgba(${solid.r}, ${solid.g}, ${solid.b}, ${isLight ? 0.28 : 0.38})`);
}

function getMiniThemeMode() {
  if (settings.miniTheme === "gaussian") return "gaussian";
  if (settings.miniTheme === "transparent") return "transparent";
  return "default";
}

function getMiniShape() {
  return settings.miniShape === "capsule" ? "capsule" : "default";
}

function getAnimPreset() {
  if (settings.animPreset === "fast" || settings.animPreset === "full") return settings.animPreset;
  return "hybrid";
}

function applySettings() {
  const lang = window.NYX_I18N ? window.NYX_I18N.normalizeLang(settings.language) : "zh-TW";
  settings.language = lang;
  const theme = settings.theme === "light" ? "light" : "dark";
  const animPreset = getAnimPreset();
  const miniModeTheme = getMiniThemeMode();
  const isMiniTranslucent = miniModeTheme !== "default";
  const isMiniGaussian = miniModeTheme === "gaussian";
  const isMiniCapsule = getMiniShape() === "capsule";
  const alignCenter = settings.lyricsAlign === "center";
  const themeChanged = Boolean(lastAppliedTheme) && lastAppliedTheme !== theme;
  if (themeChanged) {
    document.documentElement.classList.add("theme-switching");
  }
  document.body.classList.toggle("theme-light", theme === "light");
  if (themeChanged) {
    void document.documentElement.offsetHeight;
    requestAnimationFrame(() => document.documentElement.classList.remove("theme-switching"));
  }
  document.body.classList.toggle("anim-fast", animPreset === "fast");
  document.body.classList.toggle("anim-hybrid", animPreset === "hybrid");
  document.body.classList.toggle("anim-full", animPreset === "full");
  document.body.classList.toggle("mini-theme-transparent", isMiniTranslucent);
  document.body.classList.toggle("mini-theme-gaussian", isMiniGaussian);
  document.body.classList.toggle("mini-shape-capsule", isMiniCapsule);
  document.body.classList.toggle("fluid-on", Boolean(settings.fluidGlow));
  document.body.classList.toggle("motion-on", Boolean(settings.cardMotion));
  document.body.classList.toggle("lyrics-blur-on", Boolean(settings.lyricsBlur));
  document.body.classList.toggle("lyrics-align-center", alignCenter);
  document.documentElement.style.setProperty("--bg-blur", `${settings.blurStrength}px`);
  document.documentElement.style.setProperty("--lyric-size", `${settings.lyricsSize}px`);
  document.documentElement.style.setProperty("--font-weight", String(settings.fontWeight || "400"));
  const miniAlpha = Math.max(0.15, Math.min(0.85, Number(settings.miniOpacity ?? 40) / 100));
  document.documentElement.style.setProperty("--mini-glass-alpha", miniAlpha.toFixed(2));

  const cjkStack = resolveCjkFontStack(settings.fontFamily, settings.customFont, lang);
  let enPrefix = "";
  if (settings.englishFont === "custom" && settings.customEnglishFont && settings.customEnglishFont.trim()) {
    const safeEn = settings.customEnglishFont.trim().replaceAll('"', "");
    enPrefix = `"${safeEn}"`;
  } else if (ENGLISH_FONT_MAP[settings.englishFont]) {
    ensureEnglishWebFont(settings.englishFont);
    enPrefix = ENGLISH_FONT_MAP[settings.englishFont].family;
  }
  document.documentElement.style.setProperty("--font", enPrefix ? `${enPrefix}, ${cjkStack}` : cjkStack);

  if (lang !== lastAppliedLang) {
    lastAppliedLang = lang;
    if (window.NYX_I18N) window.NYX_I18N.applyI18n(lang);
    invoke("set_tray_labels", {
      show: t("tray.show"),
      play: t("tray.playPause"),
      prev: t("tray.prev"),
      next: t("tray.next"),
      quit: t("tray.quit"),
    }).catch(() => {});
    if (typeof refreshDynamicLocaleLabels === "function") refreshDynamicLocaleLabels();
  }

  if (theme !== lastAppliedTheme) {
    lastAppliedTheme = theme;
    invoke("set_app_theme", { theme }).catch(console.error);
  }
  if (isMiniMode) {
    invoke("set_mini_backdrop", {
      translucentWindow: isMiniTranslucent,
      gaussianBlur: isMiniGaussian,
      capsuleShape: isMiniCapsule,
      isLight: theme === "light",
    }).catch(console.error);
  }

  const discordSettingKey = `${settings.discordRpc ? 1 : 0}|${(settings.discordClientId || "").trim()}`;
  if (discordSettingKey !== lastDiscordSettingKey) {
    lastDiscordSettingKey = discordSettingKey;
    if (typeof syncDiscordPresence === "function") syncDiscordPresence(true);
  }

  const wantCloseToTray = Boolean(settings.closeToTray);
  if (wantCloseToTray !== lastAppliedCloseToTray) {
    lastAppliedCloseToTray = wantCloseToTray;
    invoke("set_close_to_tray", { enabled: wantCloseToTray }).catch(() => {});
  }

  applyAccentColor();
  syncSettingsControls();
  if (typeof refreshAllSegmentedPills === "function") refreshAllSegmentedPills(true);
  if (typeof syncMiniSubtitle === "function") syncMiniSubtitle();
  if (typeof renderUpdateStatus === "function") renderUpdateStatus();
  if (typeof scheduleAmbientRebake === "function") scheduleAmbientRebake();
}

// UI Elements
const el = {
  ambientImg: document.getElementById("ambient-img"),
  stage: document.getElementById("stage"),
  btnBack: document.getElementById("btn-back"),
  titlebarNowPlaying: document.getElementById("titlebar-now-playing"),
  titlebarSongTitle: document.getElementById("titlebar-song-title"),
  searchInput: document.getElementById("global-search"),
  authDot: document.getElementById("auth-dot"),
  authLabel: document.getElementById("auth-label"),
  authDesc: document.getElementById("auth-desc"),
  btnReloadEngine: document.getElementById("btn-reload-engine"),
  btnLogout: document.getElementById("btn-logout"),
  nativeStatusRow: document.getElementById("native-status-row"),
  nativeStatusDesc: document.getElementById("native-status-desc"),
  btnTestNative: document.getElementById("btn-test-native"),
  nativeTokenRow: document.getElementById("native-token-row"),
  setUserToken: document.getElementById("set-userToken"),
  btnSaveToken: document.getElementById("btn-save-token"),
  sidebarPlaylists: document.getElementById("sidebar-playlists"),
  homeContent: document.getElementById("home-content"),
  chartsContent: document.getElementById("charts-content"),
  searchSub: document.getElementById("search-sub"),
  searchContent: document.getElementById("search-content"),
  libAlbumsCount: document.getElementById("lib-albums-count"),
  libAlbumsGrid: document.getElementById("lib-albums-grid"),
  libSongsCount: document.getElementById("lib-songs-count"),
  libSongsList: document.getElementById("lib-songs-list"),
  recentSongsCount: document.getElementById("recent-songs-count"),
  recentSongsList: document.getElementById("recent-songs-list"),
  detailContent: document.getElementById("detail-content"),
  immersive: document.getElementById("immersive-overlay"),
  immArtwork: document.getElementById("imm-artwork"),
  immPlaceholder: document.getElementById("imm-placeholder"),
  immTitle: document.getElementById("imm-title"),
  immArtist: document.getElementById("imm-artist"),
  immAlbum: document.getElementById("imm-album"),
  lyricsScroll: document.getElementById("lyrics-scroll"),
  queueScroll: document.getElementById("queue-scroll"),
  dockArtwork: document.getElementById("dock-artwork"),
  dockPlaceholder: document.getElementById("dock-placeholder"),
  dockTitle: document.getElementById("dock-title"),
  dockArtist: document.getElementById("dock-artist"),
  btnDockLove: document.getElementById("btn-dock-love"),
  iconPlay: document.getElementById("icon-play"),
  iconPause: document.getElementById("icon-pause"),
  btnShuffle: document.getElementById("btn-shuffle"),
  btnRepeat: document.getElementById("btn-repeat"),
  progressSlider: document.getElementById("progress-slider"),
  timeCur: document.getElementById("time-cur"),
  timeTot: document.getElementById("time-tot"),
  volumeSlider: document.getElementById("volume-slider"),
  btnVolMute: document.getElementById("btn-vol-mute"),
  volIcoOn: document.getElementById("vol-ico-on"),
  volIcoMute: document.getElementById("vol-ico-mute"),
  // Full-Window Cinema Player
  cinemaOverlay: document.getElementById("cinema-overlay"),
  cinemaArtwork: document.getElementById("cinema-artwork"),
  cinemaPlaceholder: document.getElementById("cinema-placeholder"),
  cinemaTitle: document.getElementById("cinema-title"),
  cinemaArtist: document.getElementById("cinema-artist"),
  cinemaAlbum: document.getElementById("cinema-album"),
  cinemaProgressSlider: document.getElementById("cinema-progress-slider"),
  cinemaTimeCur: document.getElementById("cinema-time-cur"),
  cinemaTimeTot: document.getElementById("cinema-time-tot"),
  cinemaIconPlay: document.getElementById("cinema-icon-play"),
  cinemaIconPause: document.getElementById("cinema-icon-pause"),
  btnCinemaShuffle: document.getElementById("btn-cinema-shuffle"),
  btnCinemaRepeat: document.getElementById("btn-cinema-repeat"),
  btnCinemaLove: document.getElementById("btn-cinema-love"),
  cinemaVolumeSlider: document.getElementById("cinema-volume-slider"),
  btnCinemaVolMute: document.getElementById("btn-cinema-vol-mute"),
  cinemaVolOn: document.getElementById("cinema-vol-on"),
  cinemaVolMute: document.getElementById("cinema-vol-mute"),
  cinemaRightSlot: document.getElementById("cinema-right-slot"),
  // Mini player
  miniArtwork: document.getElementById("mini-artwork"),
  miniPlaceholder: document.getElementById("mini-placeholder"),
  miniTitle: document.getElementById("mini-title"),
  miniArtist: document.getElementById("mini-artist"),
  miniProgressSlider: document.getElementById("mini-progress-slider"),
  miniIconPlay: document.getElementById("mini-icon-play"),
  miniIconPause: document.getElementById("mini-icon-pause"),
  btnMiniLyrics: document.getElementById("btn-mini-lyrics"),
  btnMiniPin: document.getElementById("btn-mini-pin"),
  miniVolHud: document.getElementById("mini-vol-hud"),
  // Bottom-left user pill
  userPill: document.getElementById("user-pill"),
  userPillImg: document.getElementById("user-pill-img"),
  userPillAvatar: document.getElementById("user-pill-avatar"),
  userPillName: document.getElementById("user-pill-name"),
  // Auto-updater
  updateBanner: document.getElementById("update-banner"),
  updateBannerText: document.getElementById("update-banner-text"),
  btnBannerInstall: document.getElementById("btn-banner-install"),
  btnBannerDismiss: document.getElementById("btn-banner-dismiss"),
  appVersionBadge: document.getElementById("app-version-badge"),
  updateStatusDesc: document.getElementById("update-status-desc"),
  updateProgressWrap: document.getElementById("update-progress-wrap"),
  updateProgressFill: document.getElementById("update-progress-fill"),
  btnCheckUpdate: document.getElementById("btn-check-update"),
  btnInstallUpdate: document.getElementById("btn-install-update"),
};

function syncSettingsControls() {
  const langSel = document.getElementById("set-language");
  if (langSel) langSel.value = window.NYX_I18N ? window.NYX_I18N.normalizeLang(settings.language) : "zh-TW";

  const activeTheme = settings.theme === "light" ? "light" : "dark";
  document.querySelectorAll(".theme-choice[data-theme]").forEach((btn) => {
    const isAct = btn.dataset.theme === activeTheme;
    btn.classList.toggle("active", isAct);
    btn.setAttribute("aria-pressed", String(isAct));
  });

  const activeAnim = getAnimPreset();
  document.querySelectorAll(".anim-choice[data-anim]").forEach((btn) => {
    const isAct = btn.dataset.anim === activeAnim;
    btn.classList.toggle("active", isAct);
    btn.setAttribute("aria-pressed", String(isAct));
  });

  const activeAlign = settings.lyricsAlign === "center" ? "center" : "left";
  document.querySelectorAll(".align-choice[data-lyrics-align]").forEach((btn) => {
    const isAct = btn.dataset.lyricsAlign === activeAlign;
    btn.classList.toggle("active", isAct);
    btn.setAttribute("aria-pressed", String(isAct));
  });

  const customAccentRow = document.getElementById("custom-accent-row");
  if (customAccentRow) customAccentRow.classList.toggle("hidden", Boolean(settings.artworkAccent));
  const customAccentHex = String(settings.customAccent || "#4f46e5").toLowerCase();
  const customAccentInput = document.getElementById("set-customAccent");
  if (customAccentInput && document.activeElement !== customAccentInput) customAccentInput.value = customAccentHex;
  document.querySelectorAll(".accent-swatch[data-color]").forEach((btn) => {
    btn.classList.toggle("active", (btn.dataset.color || "").toLowerCase() === customAccentHex);
  });

  const miniThemeMode = getMiniThemeMode();
  const miniThemeSel = document.getElementById("set-miniTheme");
  if (miniThemeSel) miniThemeSel.value = miniThemeMode;
  const miniShapeSel = document.getElementById("set-miniShape");
  if (miniShapeSel) miniShapeSel.value = getMiniShape();
  const miniOpRow = document.getElementById("mini-opacity-row");
  if (miniOpRow) miniOpRow.classList.toggle("hidden", miniThemeMode === "default");
  const miniOpRange = document.getElementById("set-miniOpacity");
  const miniOpVal = document.getElementById("val-miniOpacity");
  const opNum = Number(settings.miniOpacity ?? 40);
  if (miniOpRange) {
    miniOpRange.value = String(opNum);
    setSliderFill(miniOpRange);
  }
  if (miniOpVal) miniOpVal.textContent = String(opNum);

  for (const key of ["fluidGlow", "artworkAccent", "cardMotion", "karaokeLyrics", "lyricsBlur", "miniOnTop", "miniLyrics", "closeToTray", "discordRpc", "autoCheckUpdate"]) {
    const input = document.getElementById(`set-${key}`);
    if (input) input.checked = Boolean(settings[key]);
  }
  const discordIdRow = document.getElementById("discord-id-row");
  if (discordIdRow) discordIdRow.classList.toggle("hidden", !settings.discordRpc);
  const discordIdInput = document.getElementById("set-discordClientId");
  if (discordIdInput && document.activeElement !== discordIdInput) discordIdInput.value = settings.discordClientId || "";

  const dnInput = document.getElementById("set-displayName");
  if (dnInput && document.activeElement !== dnInput) dnInput.value = settings.displayName || "";
  const avInput = document.getElementById("set-avatarUrl");
  if (avInput && document.activeElement !== avInput) {
    avInput.value = (settings.avatarUrl || "").startsWith("data:") ? t("set.avatarLocalPicked") : (settings.avatarUrl || "");
  }

  const enFontSel = document.getElementById("set-englishFont");
  if (enFontSel) enFontSel.value = settings.englishFont || "default";
  const customEnRow = document.getElementById("custom-english-font-row");
  if (customEnRow) customEnRow.classList.toggle("hidden", settings.englishFont !== "custom");
  const customEnInput = document.getElementById("set-customEnglishFont");
  if (customEnInput && document.activeElement !== customEnInput) customEnInput.value = settings.customEnglishFont || "";

  const fontSel = document.getElementById("set-fontFamily");
  if (fontSel) fontSel.value = settings.fontFamily || "default";
  const customRow = document.getElementById("custom-font-row");
  if (customRow) customRow.classList.toggle("hidden", settings.fontFamily !== "custom");
  const customInput = document.getElementById("set-customFont");
  if (customInput && document.activeElement !== customInput) customInput.value = settings.customFont || "";
  const weightSel = document.getElementById("set-fontWeight");
  if (weightSel) weightSel.value = String(settings.fontWeight || "400");

  const blurRange = document.getElementById("set-blurStrength");
  const blurVal = document.getElementById("val-blurStrength");
  if (blurRange) {
    blurRange.value = String(settings.blurStrength);
    setSliderFill(blurRange);
  }
  if (blurVal) blurVal.textContent = String(settings.blurStrength);

  const lyrRange = document.getElementById("set-lyricsSize");
  const lyrVal = document.getElementById("val-lyricsSize");
  if (lyrRange) {
    lyrRange.value = String(settings.lyricsSize);
    setSliderFill(lyrRange);
  }
  if (lyrVal) lyrVal.textContent = String(settings.lyricsSize);

  el.btnMiniPin.classList.toggle("active", Boolean(settings.miniOnTop));
  el.btnMiniPin.setAttribute("aria-pressed", String(Boolean(settings.miniOnTop)));
  if (el.btnMiniLyrics) {
    el.btnMiniLyrics.classList.toggle("active", Boolean(settings.miniLyrics));
    el.btnMiniLyrics.setAttribute("aria-pressed", String(Boolean(settings.miniLyrics)));
  }
}

document.getElementById("set-displayName").addEventListener("input", (e) => {
  settings.displayName = e.target.value;
  saveSettings();
  renderUserPill();
});

document.getElementById("set-avatarUrl").addEventListener("input", (e) => {
  const val = e.target.value.trim();
  if (!val.startsWith("data:") && val !== t("set.avatarLocalPicked") && val !== "(已選擇本機圖片)") {
    settings.avatarUrl = val;
    saveSettings();
    renderUserPill();
  }
});

document.getElementById("set-avatarFile").addEventListener("change", (e) => {
  const file = e.target.files && e.target.files[0];
  if (!file) return;
  const reader = new FileReader();
  reader.onload = () => {
    if (typeof reader.result === "string") {
      settings.avatarUrl = reader.result;
      saveSettings();
      syncSettingsControls();
      renderUserPill();
    }
  };
  reader.readAsDataURL(file);
});

document.getElementById("set-language").addEventListener("change", (e) => {
  settings.language = e.target.value;
  saveSettings();
  applySettings();
  loadHomeAndCharts(true);
});

document.getElementById("set-englishFont").addEventListener("change", (e) => {
  settings.englishFont = e.target.value;
  saveSettings();
  applySettings();
});

document.getElementById("set-customEnglishFont").addEventListener("input", (e) => {
  settings.customEnglishFont = e.target.value;
  saveSettings();
  applySettings();
});

document.getElementById("set-fontFamily").addEventListener("change", (e) => {
  settings.fontFamily = e.target.value;
  saveSettings();
  applySettings();
});

document.getElementById("set-customFont").addEventListener("input", (e) => {
  settings.customFont = e.target.value;
  saveSettings();
  applySettings();
});

document.getElementById("set-fontWeight").addEventListener("change", (e) => {
  settings.fontWeight = e.target.value;
  saveSettings();
  applySettings();
});

document.querySelectorAll(".theme-choice[data-theme]").forEach((btn) => {
  btn.addEventListener("click", () => {
    settings.theme = btn.dataset.theme === "light" ? "light" : "dark";
    saveSettings();
    applySettings();
  });
});

document.querySelectorAll(".anim-choice[data-anim]").forEach((btn) => {
  btn.addEventListener("click", () => {
    const v = btn.dataset.anim;
    settings.animPreset = v === "fast" || v === "full" ? v : "hybrid";
    saveSettings();
    applySettings();
  });
});

document.querySelectorAll(".align-choice[data-lyrics-align]").forEach((btn) => {
  btn.addEventListener("click", () => {
    settings.lyricsAlign = btn.dataset.lyricsAlign === "center" ? "center" : "left";
    saveSettings();
    applySettings();
  });
});

document.querySelectorAll(".accent-swatch[data-color]").forEach((btn) => {
  btn.addEventListener("click", () => {
    settings.customAccent = btn.dataset.color || "#fa2d48";
    saveSettings();
    applySettings();
  });
});

document.getElementById("set-customAccent").addEventListener("input", (e) => {
  settings.customAccent = e.target.value;
  saveSettings();
  applySettings();
});

document.getElementById("set-discordClientId").addEventListener("input", (e) => {
  settings.discordClientId = e.target.value.trim();
  saveSettings();
  applySettings();
});

document.getElementById("set-miniTheme").addEventListener("change", (e) => {
  const val = e.target.value;
  settings.miniTheme = val === "gaussian" || val === "transparent" ? val : "default";
  saveSettings();
  applySettings();
});

document.getElementById("set-miniShape").addEventListener("change", (e) => {
  settings.miniShape = e.target.value === "capsule" ? "capsule" : "default";
  saveSettings();
  applySettings();
});

document.getElementById("set-miniOpacity").addEventListener("input", (e) => {
  settings.miniOpacity = Number(e.target.value);
  saveSettings();
  applySettings();
});

// Bind Settings Controls
for (const key of ["fluidGlow", "artworkAccent", "cardMotion", "karaokeLyrics", "lyricsBlur", "miniOnTop", "miniLyrics", "closeToTray", "discordRpc", "autoCheckUpdate"]) {
  const input = document.getElementById(`set-${key}`);
  if (input) {
    input.addEventListener("change", () => {
      settings[key] = input.checked;
      saveSettings();
      applySettings();
      if (key === "karaokeLyrics") {
        renderLyricLines();
      }
      if (key === "miniOnTop" && isMiniMode) {
        invoke("set_always_on_top", { alwaysOnTop: settings.miniOnTop }).catch(console.error);
      }
    });
  }
}

document.getElementById("set-blurStrength").addEventListener("input", (e) => {
  settings.blurStrength = Number(e.target.value);
  saveSettings();
  applySettings();
});

document.getElementById("set-lyricsSize").addEventListener("input", (e) => {
  settings.lyricsSize = Number(e.target.value);
  saveSettings();
  applySettings();
});

document.getElementById("btn-clear-cache").addEventListener("click", () => {
  try {
    localStorage.removeItem("nyx_cache_home");
    localStorage.removeItem("nyx_cache_library");
    localStorage.removeItem("nyx_cache_profile");
  } catch (_) {}
  if (typeof lyricsCache !== "undefined") lyricsCache.clear();
  if (typeof detailCache !== "undefined") detailCache.clear();
  hasCachedHome = false;
  homeLiveLoaded = false;
  homeLoadedAuthed = false;
  libraryLiveLoaded = false;
  cachedProfile = { name: "", avatar: "" };
  renderUserPill();
  showToast(t("toast.cacheCleared"));
  loadHomeAndCharts(true);
  if (engineState.authorized) loadLibrary(true);
});

document.getElementById("btn-reset-settings").addEventListener("click", () => {
  const prevSettings = { ...settings };
  settings = { ...DEFAULT_SETTINGS };
  saveSettings();
  applySettings();
  renderLyricLines();
  syncDiscordPresence(true);
  showToast(t("toast.settingsReset"), false, {
    label: t("toast.undo"),
    onClick: () => {
      settings = { ...prevSettings };
      saveSettings();
      applySettings();
      renderLyricLines();
      syncDiscordPresence(true);
      showToast(t("toast.settingsRestored"));
    },
  });
});

// App State
let engineState = { ready: false, authorized: false };
let currentView = "home";
let viewHistory = [];
let homeLoaded = false;
let libraryLoaded = false;
let libraryPlaylists = [];
let pendingPlaylistTrack = null;
let lastQueueSig = "";
let awaitingLogin = false;
let isMiniMode = false;
let currentSongId = "";
let currentCatalogId = "";
let currentArt = "";
let lyricLines = [];
let activeLyricIdx = -1;
let isScrubbing = false;
let lastPosSec = 0;
let lastDurSec = 0;
let lastSyncAt = 0;
let ignoreRemoteTimeUntil = 0;

function formatTimeSec(sec) {
  const s = Math.max(0, Math.floor(sec || 0));
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return `${m}:${String(rem).padStart(2, "0")}`;
}

function escapeHtml(str) {
  return String(str || "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

// Toast Notifications & Context Menu / Playlist Picker
const actionMenuEl = document.getElementById("action-menu");
const playlistModalEl = document.getElementById("playlist-modal");
const plModalListEl = document.getElementById("pl-modal-list");
const plModalSongEl = document.getElementById("pl-modal-song");
const plNewNameEl = document.getElementById("pl-new-name");
const toastContainerEl = document.getElementById("toast-container");
const immActionsEl = document.getElementById("imm-actions");

function showToast(message, isError = false, action = null) {
  if (!toastContainerEl || !message) return;
  const toast = document.createElement("div");
  const hasAction = Boolean(action && action.label && typeof action.onClick === "function");
  const persistent = Boolean(isError || hasAction);
  toast.className = `toast ${isError ? "toast-error" : ""} ${persistent ? "toast-interactive" : ""}`.trim();
  toast.setAttribute("role", isError ? "alert" : "status");
  toast.setAttribute("aria-live", isError ? "assertive" : "polite");

  const dismissToast = () => {
    toast.classList.remove("show");
    setTimeout(() => toast.remove(), 220);
  };

  const span = document.createElement("span");
  span.textContent = message;
  toast.appendChild(span);

  if (hasAction) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "toast-action-btn";
    btn.textContent = action.label;
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      dismissToast();
      action.onClick();
    });
    toast.appendChild(btn);
  }

  if (persistent) {
    const closeBtn = document.createElement("button");
    closeBtn.type = "button";
    closeBtn.className = "toast-close-btn";
    closeBtn.textContent = "×";
    closeBtn.setAttribute("aria-label", t("toast.dismiss"));
    closeBtn.title = t("toast.dismiss");
    closeBtn.addEventListener("click", (e) => {
      e.stopPropagation();
      dismissToast();
    });
    toast.appendChild(closeBtn);
  }

  toastContainerEl.appendChild(toast);
  requestAnimationFrame(() => toast.classList.add("show"));
  if (!persistent) {
    setTimeout(dismissToast, 2600);
  }
}

function confirmDestructiveAction({ title, body, confirmLabel }) {
  const dlg = document.getElementById("confirm-dialog");
  const titleEl = document.getElementById("confirm-dialog-title");
  const bodyEl = document.getElementById("confirm-dialog-body");
  const cancelBtn = document.getElementById("btn-confirm-cancel");
  const okBtn = document.getElementById("btn-confirm-ok");
  if (!dlg || typeof dlg.showModal !== "function") {
    return Promise.resolve(true);
  }
  const prevFocus = document.activeElement;
  if (titleEl) titleEl.textContent = title;
  if (bodyEl) bodyEl.textContent = body;
  if (okBtn) okBtn.textContent = confirmLabel;
  return new Promise((resolve) => {
    let settled = false;
    const finish = (val) => {
      if (settled) return;
      settled = true;
      cancelBtn.removeEventListener("click", onCancel);
      okBtn.removeEventListener("click", onOk);
      dlg.removeEventListener("cancel", onCancel);
      if (dlg.open) dlg.close();
      if (prevFocus && typeof prevFocus.focus === "function") {
        try { prevFocus.focus(); } catch (_) {}
      }
      resolve(val);
    };
    const onCancel = (e) => {
      if (e) e.preventDefault();
      finish(false);
    };
    const onOk = () => finish(true);
    cancelBtn.addEventListener("click", onCancel);
    okBtn.addEventListener("click", onOk);
    dlg.addEventListener("cancel", onCancel);
    dlg.showModal();
    cancelBtn.focus();
  });
}

// Continuity Motion Engine (Apple critically-damped spring + 1:1 FLIP Artwork Morph + Fluid Pills)
const NYX_SPRING = "cubic-bezier(0.32, 0.72, 0, 1)";
const NYX_PILL_SPRING = "cubic-bezier(0.28, 1.12, 0.36, 1)";

function prefersReducedMotion() {
  return Boolean(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
}

function nyxDur(ms) {
  if (!ms || ms <= 0 || prefersReducedMotion()) return 0;
  const preset = getAnimPreset();
  const scale = preset === "fast" ? 0.62 : preset === "full" ? 1.28 : 1.0;
  const scaled = Math.round(ms * scale);
  return ms < 80 ? Math.max(1, scaled) : Math.max(80, scaled);
}

function rectToClipInset(frameRect, boxRect, radiusPx) {
  const top = Math.max(0, boxRect.top - frameRect.top);
  const left = Math.max(0, boxRect.left - frameRect.left);
  const right = Math.max(0, frameRect.right - boxRect.right);
  const bottom = Math.max(0, frameRect.bottom - boxRect.bottom);
  return `inset(${top.toFixed(1)}px ${right.toFixed(1)}px ${bottom.toFixed(1)}px ${left.toFixed(1)}px round ${radiusPx}px)`;
}

function parseRadiusPx(radiusStr, boxSize) {
  const s = String(radiusStr || "12px").trim();
  if (s.endsWith("%")) return (parseFloat(s) / 100) * boxSize;
  const px = parseFloat(s);
  return Number.isFinite(px) ? px : 12;
}

const activeFlyers = new Set();
let activeDetailFlyer = null;

function cancelAllArtworkFlyers() {
  for (const h of Array.from(activeFlyers)) {
    h.cancel();
  }
  activeDetailFlyer = null;
}

function normalizeFlyShadow(shadowStr, scaleFactor = 1) {
  const s = String(shadowStr || "").trim();
  if (!s || s === "none") return "0px 0px 0px 0px rgba(0, 0, 0, 0)";
  if (Math.abs(scaleFactor - 1) < 0.005) return s;
  return s.replace(/(-?\d*\.?\d+)px/g, (_, num) => `${(parseFloat(num) * scaleFactor).toFixed(2)}px`);
}

function nyxFlyArtwork(fromRect, fromRadius, toEl, artSrc, durationMs = 420, easing = NYX_SPRING, fromShadow = "") {
  if (!fromRect || !toEl || !fromRect.width || !fromRect.height) return null;
  let toRect = toEl.getBoundingClientRect();
  if (!toRect.width || !toRect.height) return null;
  const src = artSrc || (toEl.tagName === "IMG" ? toEl.src : (toEl.querySelector("img") && toEl.querySelector("img").src) || "");
  if (!src) return null;

  const toCS = getComputedStyle(toEl);
  const toRadiusStr = toCS.borderRadius || "12px";
  const toShadowRaw = toCS.boxShadow || "none";
  const fromR = parseRadiusPx(fromRadius, fromRect.width);
  const toR = parseRadiusPx(toRadiusStr, toRect.width);
  const isCircle =
    String(fromRadius || "").includes("50%") ||
    String(toRadiusStr).includes("50%") ||
    fromR >= fromRect.width * 0.45 ||
    toR >= toRect.width * 0.45;

  // Always rasterize the flyer at the larger box size so artwork stays razor-sharp and corners stay proportional
  const expanding = toRect.width >= fromRect.width;
  const baseRect = expanding ? toRect : fromRect;
  const scaleX = (expanding ? fromRect.width : toRect.width) / Math.max(1, baseRect.width);
  const scaleY = (expanding ? fromRect.height : toRect.height) / Math.max(1, baseRect.height);
  const smallScale = Math.min(scaleX, scaleY);

  const flyer = document.createElement("img");
  flyer.src = src;
  flyer.alt = "";
  flyer.className = "nyx-fly-art";
  flyer.style.left = `${baseRect.left}px`;
  flyer.style.top = `${baseRect.top}px`;
  flyer.style.width = `${baseRect.width}px`;
  flyer.style.height = `${baseRect.height}px`;
  document.body.appendChild(flyer);

  let currentTarget = toEl;
  const zeroShadow = "0px 0px 0px 0px rgba(0, 0, 0, 0)";
  const useBehindTargetShadow = currentTarget.tagName !== "IMG";
  let targetShadowAnim = null;

  const hideTarget = (node, shadowStr, durMs) => {
    if (!node) return;
    if (node.tagName !== "IMG") {
      node.classList.add("nyx-fly-target-hidden");
      if (shadowStr && shadowStr !== "none" && durMs > 0) {
        if (targetShadowAnim) {
          try { targetShadowAnim.cancel(); } catch (_) {}
        }
        const delayMs = Math.round(durMs * 0.25);
        targetShadowAnim = node.animate(
          [{ boxShadow: zeroShadow }, { boxShadow: shadowStr }],
          { duration: Math.max(1, durMs - delayMs), delay: delayMs, easing, fill: "backwards" }
        );
      }
    } else {
      node.style.visibility = "hidden";
    }
  };

  const showTarget = (node) => {
    if (targetShadowAnim) {
      try { targetShadowAnim.cancel(); } catch (_) {}
      targetShadowAnim = null;
    }
    if (!node) return;
    node.classList.remove("nyx-fly-target-hidden");
    node.style.visibility = "";
  };

  const invScale = 1 / Math.max(0.05, smallScale);
  const startRadius = isCircle ? "50%" : `${(expanding ? fromR * invScale : fromR).toFixed(1)}px`;
  const endRadius = isCircle ? "50%" : `${(expanding ? toR : toR * invScale).toFixed(1)}px`;
  const startShadow = normalizeFlyShadow(fromShadow, expanding ? invScale : 1);
  const endShadow = useBehindTargetShadow ? zeroShadow : normalizeFlyShadow(toShadowRaw, expanding ? 1 : invScale);
  const startTransform = expanding
    ? `translate3d(${(fromRect.left - toRect.left).toFixed(2)}px, ${(fromRect.top - toRect.top).toFixed(2)}px, 0) scale(${scaleX.toFixed(5)}, ${scaleY.toFixed(5)})`
    : "translate3d(0, 0, 0) scale(1, 1)";
  const endTransform = expanding
    ? "translate3d(0, 0, 0) scale(1, 1)"
    : `translate3d(${(toRect.left - fromRect.left).toFixed(2)}px, ${(toRect.top - fromRect.top).toFixed(2)}px, 0) scale(${scaleX.toFixed(5)}, ${scaleY.toFixed(5)})`;

  const totalDur = nyxDur(durationMs);
  hideTarget(currentTarget, toShadowRaw, totalDur);
  const startedAt = performance.now();
  const keyframes = useBehindTargetShadow
    ? [
        { transform: startTransform, borderRadius: startRadius, boxShadow: startShadow, offset: 0 },
        { boxShadow: zeroShadow, offset: 0.65 },
        { transform: endTransform, borderRadius: endRadius, boxShadow: zeroShadow, offset: 1 },
      ]
    : [
        { transform: startTransform, borderRadius: startRadius, boxShadow: startShadow },
        { transform: endTransform, borderRadius: endRadius, boxShadow: endShadow },
      ];
  let anim = flyer.animate(keyframes, { duration: totalDur, easing, fill: "forwards" });

  let cleaned = false;
  let safetyTimer = 0;
  const cleanup = () => {
    if (cleaned) return;
    cleaned = true;
    if (safetyTimer) {
      clearTimeout(safetyTimer);
      safetyTimer = 0;
    }
    showTarget(currentTarget);
    flyer.remove();
    activeFlyers.delete(handle);
    if (activeDetailFlyer === handle) activeDetailFlyer = null;
  };

  const bindAnimCleanup = (a, waitMs) => {
    a.onfinish = cleanup;
    a.oncancel = cleanup;
    if (safetyTimer) clearTimeout(safetyTimer);
    safetyTimer = setTimeout(() => {
      try {
        a.cancel();
      } catch (_) {}
      cleanup();
    }, waitMs + 180);
  };

  const handle = {
    get anim() {
      return anim;
    },
    isActive: () => !cleaned,
    retarget: (nextEl) => {
      if (cleaned || !nextEl) return;
      showTarget(currentTarget);
      currentTarget = nextEl;
      const nextRect = nextEl.getBoundingClientRect();
      const nextCS = getComputedStyle(nextEl);
      const remMs = Math.max(120, Math.round(totalDur - (performance.now() - startedAt)));
      hideTarget(currentTarget, nextCS.boxShadow || "none", remMs);
      if (
        nextRect.width > 0 &&
        nextRect.height > 0 &&
        (Math.abs(nextRect.left - toRect.left) > 0.5 ||
          Math.abs(nextRect.top - toRect.top) > 0.5 ||
          Math.abs(nextRect.width - toRect.width) > 0.5 ||
          Math.abs(nextRect.height - toRect.height) > 0.5)
      ) {
        const curRect = flyer.getBoundingClientRect();
        const curCS = getComputedStyle(flyer);
        toRect = nextRect;
        anim.onfinish = null;
        anim.oncancel = null;
        try {
          anim.cancel();
        } catch (_) {}
        flyer.style.left = `${nextRect.left}px`;
        flyer.style.top = `${nextRect.top}px`;
        flyer.style.width = `${nextRect.width}px`;
        flyer.style.height = `${nextRect.height}px`;
        const rSx = curRect.width / Math.max(1, nextRect.width);
        const rSy = curRect.height / Math.max(1, nextRect.height);
        const rInv = 1 / Math.max(0.05, Math.min(rSx, rSy));
        const rStartRad = isCircle ? "50%" : `${(parseRadiusPx(curCS.borderRadius, curRect.width) * rInv).toFixed(1)}px`;
        const rEndRad = isCircle ? "50%" : `${parseRadiusPx(nextCS.borderRadius, nextRect.width).toFixed(1)}px`;
        const rEndShadow = nextEl.tagName !== "IMG" ? zeroShadow : normalizeFlyShadow(nextCS.boxShadow, 1);
        anim = flyer.animate(
          [
            {
              transform: `translate3d(${(curRect.left - nextRect.left).toFixed(2)}px, ${(curRect.top - nextRect.top).toFixed(2)}px, 0) scale(${rSx.toFixed(5)}, ${rSy.toFixed(5)})`,
              borderRadius: rStartRad,
              boxShadow: normalizeFlyShadow(curCS.boxShadow, rInv),
            },
            {
              transform: "translate3d(0, 0, 0) scale(1, 1)",
              borderRadius: rEndRad,
              boxShadow: rEndShadow,
            },
          ],
          { duration: remMs, easing, fill: "forwards" }
        );
        bindAnimCleanup(anim, remMs);
      }
    },
    cancel: () => {
      try {
        anim.cancel();
      } catch (_) {}
      cleanup();
    },
  };
  activeFlyers.add(handle);
  bindAnimCleanup(anim, totalDur);
  return handle;
}

const segmentedPillControllers = [];

function attachSegmentedPill(container, btnSelector) {
  if (!container || container.classList.contains("has-seg-pill")) return null;
  container.classList.add("has-seg-pill");
  const pill = document.createElement("div");
  pill.className = "nyx-seg-pill";
  pill.setAttribute("aria-hidden", "true");
  container.prepend(pill);

  const sync = (animate = true) => {
    const active = container.querySelector(`${btnSelector}.active`);
    if (!active) {
      pill.style.opacity = "0";
      return;
    }
    const cRect = container.getBoundingClientRect();
    const bRect = active.getBoundingClientRect();
    if (!cRect.width || !bRect.width) return;
    pill.style.opacity = "1";
    const x = bRect.left - cRect.left - (container.clientLeft || 0);
    const w = bRect.width;
    const hasPrev = pill.dataset.x !== undefined && pill.dataset.w !== undefined;
    const prevX = hasPrev ? parseFloat(pill.dataset.x) : x;
    const prevW = hasPrev ? parseFloat(pill.dataset.w) : w;
    pill.dataset.x = String(x);
    pill.dataset.w = String(w);

    pill.getAnimations().forEach((a) => a.cancel());
    if (!animate || !hasPrev || (Math.abs(prevX - x) < 0.5 && Math.abs(prevW - w) < 0.5)) {
      pill.style.transform = `translate3d(${x}px, 0, 0)`;
      pill.style.width = `${w}px`;
      return;
    }

    const dist = Math.abs(x - prevX);
    const midX = (prevX + x) / 2;
    const stretchW = Math.min(cRect.width - 8, Math.max(prevW, w) + Math.min(20, dist * 0.22));
    const shiftMid = midX - (stretchW - (prevW + w) / 2) / 2;
    const anim = pill.animate(
      [
        { transform: `translate3d(${prevX}px, 0, 0) scaleY(1)`, width: `${prevW}px` },
        { transform: `translate3d(${shiftMid}px, 0, 0) scaleY(0.93)`, width: `${stretchW}px`, offset: 0.42 },
        { transform: `translate3d(${x}px, 0, 0) scaleY(1)`, width: `${w}px` },
      ],
      { duration: nyxDur(340), easing: NYX_PILL_SPRING, fill: "forwards" }
    );
    anim.onfinish = () => {
      pill.style.transform = `translate3d(${x}px, 0, 0)`;
      pill.style.width = `${w}px`;
      anim.cancel();
    };
  };

  const ctrl = { container, sync };
  segmentedPillControllers.push(ctrl);
  requestAnimationFrame(() => sync(false));
  return ctrl;
}

function refreshAllSegmentedPills(animate = false) {
  requestAnimationFrame(() => {
    segmentedPillControllers.forEach((c) => c.sync(animate));
  });
}

window.addEventListener("resize", () => refreshAllSegmentedPills(false));

let actionMenuCloseToken = 0;

function closeActionMenu(instant = false) {
  if (!actionMenuEl || actionMenuEl.classList.contains("hidden")) return;
  const tok = ++actionMenuCloseToken;
  actionMenuEl.getAnimations().forEach((a) => a.cancel());
  if (instant) {
    actionMenuEl.classList.add("hidden");
    return;
  }
  const closeDur = nyxDur(150);
  const anim = actionMenuEl.animate(
    [
      { opacity: 1, transform: "scale(1)", filter: "blur(0px)" },
      { opacity: 0, transform: "scale(0.86)", filter: "blur(3px)" },
    ],
    { duration: closeDur, easing: NYX_SPRING, fill: "forwards" }
  );
  let done = false;
  const finish = () => {
    if (done) return;
    done = true;
    if (tok !== actionMenuCloseToken) return;
    actionMenuEl.classList.add("hidden");
    try {
      anim.cancel();
    } catch (_) {}
  };
  anim.onfinish = finish;
  setTimeout(finish, closeDur + 100);
}

let lastPlaylistModalTrigger = null;
let lastImmersiveTrigger = null;
let lastCinemaTrigger = null;

function syncOverlayInert() {
  const shell = document.querySelector(".app-shell");
  const plOpen = Boolean(playlistModalEl && !playlistModalEl.classList.contains("hidden"));
  const cinOpen = Boolean(cinemaOpen);
  const immOpen = Boolean(immersiveOpen && !cinOpen);
  if (shell) shell.inert = plOpen || cinOpen;
  if (el.cinemaOverlay) el.cinemaOverlay.inert = plOpen;
  if (el.stage) el.stage.inert = immOpen;
}

function closePlaylistModal() {
  if (playlistModalEl) playlistModalEl.classList.add("hidden");
  pendingPlaylistTrack = null;
  syncOverlayInert();
  const restore = lastPlaylistModalTrigger;
  lastPlaylistModalTrigger = null;
  if (restore && document.contains(restore) && typeof restore.focus === "function") {
    try { restore.focus(); } catch (_) {}
  }
}

async function playStationCard(stationId, stationName = "") {
  if (!stationId) return;
  try {
    await rpc("playItem", { id: stationId, type: "stations" });
    showToast(t("toast.playingStation", { name: stationName || t("station.subtitle") }));
  } catch (err) {
    showToast((err && err.message) || t("toast.stationFailed"), true);
  }
}

async function performTrackAction(action, item) {
  if (!item || (!item.id && action !== "goToArtist")) return;
  try {
    switch (action) {
      case "playNow":
        if (item.type === "stations" || item.type === "station") {
          await playStationCard(item.id, item.title);
        } else {
          await rpc("playItem", { id: item.id, type: item.type || "songs" });
        }
        break;
      case "shuffleNow":
        await rpc("playItem", { id: item.id, type: item.type || "playlists", shuffle: true });
        break;
      case "playNext":
        await rpc("playNext", { id: item.id, type: item.type || "songs" });
        showToast(t("toast.playNextAdded", { title: item.title || t("common.itemFallback") }));
        break;
      case "playLater":
        await rpc("playLater", { id: item.id, type: item.type || "songs" });
        showToast(t("toast.playLaterAdded", { title: item.title || t("common.itemFallback") }));
        break;
      case "goToArtist":
        await openArtist({
          artistName: item.artist || "",
          songCatalogId: item.catalogId || "",
          songId: item.id || "",
        });
        break;
      case "startStation": {
        const res = await rpc("startTrackStation", {
          id: item.id,
          catalogId: item.catalogId || "",
        });
        showToast(t("toast.playingStation", { name: (res && res.stationName) || item.title || t("station.subtitle") }));
        break;
      }
      case "addToPlaylist":
        await openPlaylistModal(item);
        break;
      case "addToLibrary":
        await rpc("addToLibrary", {
          id: item.id,
          catalogId: item.catalogId || "",
          type: item.type || "songs",
        });
        showToast(t("toast.libraryAdded", { title: item.title || t("common.itemFallback") }));
        libraryLiveLoaded = false;
        loadLibrary(true);
        break;
      case "loveSong":
        await rpc("loveSong", {
          id: item.id,
          catalogId: item.catalogId || "",
        });
        setTrackLovedState(item, true, true);
        showToast(t("toast.loved", { title: item.title || t("common.songFallback") }));
        break;
    }
  } catch (err) {
    showToast(err && err.message ? err.message : t("toast.actionFailed"), true);
  }
}

function openItemActionMenu(item, clientX, clientY, isCollection = false, anchorX = null, anchorY = null) {
  if (!actionMenuEl || !item || !item.id) return;
  ++actionMenuCloseToken;
  actionMenuEl.getAnimations().forEach((a) => a.cancel());

  const isLibItem = String(item.type || "").startsWith("library-");
  const isStation = item.type === "stations" || item.type === "station";
  const rows = [];
  if (isCollection) {
    rows.push({ action: "playNow", label: t("menu.playNow"), ico: "play" });
    if (!isStation) {
      rows.push({ action: "shuffleNow", label: t("menu.shuffleNow"), ico: "shuffle" });
    }
  }
  rows.push(
    { action: "playNext", label: t("menu.playNext"), ico: "next" },
    { action: "playLater", label: t("menu.playLater"), ico: "later" }
  );
  if (!isCollection) {
    rows.push({ sep: true });
    if (item.artist) {
      rows.push({ action: "goToArtist", label: t("menu.goToArtist"), ico: "artist" });
    }
    rows.push({ action: "startStation", label: t("menu.startStation"), ico: "radio" });
    rows.push({ sep: true }, { action: "addToPlaylist", label: t("menu.addToPlaylist"), ico: "playlist" });
  }
  if (!isLibItem && !isStation) {
    rows.push({ action: "addToLibrary", label: t("menu.addToLibrary"), ico: "plus" });
  }
  if (!isCollection) {
    rows.push({ action: "loveSong", label: t("menu.loveSong"), ico: "heart" });
  }

  const icons = {
    play: `<svg viewBox="0 0 24 24" width="14" height="14"><path fill="currentColor" d="M8 5v14l11-7z"/></svg>`,
    shuffle: `<svg viewBox="0 0 24 24" width="14" height="14"><path fill="currentColor" d="M10.59 9.17L5.41 4 4 5.41l5.17 5.17 1.42-1.41zM14.5 4l2.04 2.04L4 18.59 5.41 20 17.96 7.46 20 9.5V4h-5.5zm.33 9.41l-1.41 1.41 3.13 3.13L14.5 20H20v-5.5l-2.04 2.04-3.13-3.13z"/></svg>`,
    next: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="5 4 15 12 5 20 5 4"/><line x1="19" y1="5" x2="19" y2="19"/></svg>`,
    later: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="8" y1="6" x2="21" y2="6"/><line x1="8" y1="12" x2="21" y2="12"/><line x1="8" y1="18" x2="21" y2="18"/><line x1="3" y1="6" x2="3.01" y2="6"/><line x1="3" y1="12" x2="3.01" y2="12"/><line x1="3" y1="18" x2="3.01" y2="18"/></svg>`,
    artist: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="8" r="4"/><path d="M5 20a7 7 0 0 1 14 0"/></svg>`,
    radio: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="2"/><path d="M16.24 7.76a6 6 0 0 1 0 8.49m-8.48-.01a6 6 0 0 1 0-8.49m11.31-2.82a10 10 0 0 1 0 14.14m-14.14 0a10 10 0 0 1 0-14.14"/></svg>`,
    playlist: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M12 5v14M5 12h14"/></svg>`,
    plus: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><rect x="3" y="3" width="18" height="18" rx="4"/><path d="M12 8v8M8 12h8"/></svg>`,
    heart: `<svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20.84 4.61a5.5 5.5 0 0 0-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 0 0-7.78 7.78l1.06 1.06L12 21.23l7.78-7.78 1.06-1.06a5.5 5.5 0 0 0 0-7.78z"/></svg>`,
  };

  actionMenuEl.innerHTML = rows
    .map((r) =>
      r.sep
        ? `<div class="action-sep"></div>`
        : `<button type="button" class="action-item" data-action="${r.action}">
            <span class="action-ico">${icons[r.ico] || ""}</span>
            <span>${r.label}</span>
          </button>`
    )
    .join("");

  actionMenuEl.classList.remove("hidden");
  const rect = actionMenuEl.getBoundingClientRect();
  const x = Math.max(12, Math.min(clientX, window.innerWidth - rect.width - 12));
  const y = Math.max(12, Math.min(clientY, window.innerHeight - rect.height - 12));
  actionMenuEl.style.left = `${x}px`;
  actionMenuEl.style.top = `${y}px`;

  const ax = typeof anchorX === "number" ? anchorX : clientX;
  const ay = typeof anchorY === "number" ? anchorY : clientY;
  const ox = Math.max(10, Math.min(rect.width - 10, ax - x));
  const oy = Math.max(10, Math.min(rect.height - 10, ay - y));
  actionMenuEl.style.transformOrigin = `${ox.toFixed(0)}px ${oy.toFixed(0)}px`;

  actionMenuEl.querySelectorAll(".action-item").forEach((btn) => {
    btn.addEventListener("click", (e) => {
      e.stopPropagation();
      const act = btn.dataset.action;
      closeActionMenu(true);
      performTrackAction(act, item);
    });
  });
}

async function openPlaylistModal(track) {
  if (!engineState.authorized) {
    showToast(t("toast.signInRequired"), true);
    return;
  }
  lastPlaylistModalTrigger = document.activeElement;
  pendingPlaylistTrack = track;
  if (plModalSongEl) {
    plModalSongEl.textContent = `${track.title || t("common.songFallback")}${track.artist ? ` · ${track.artist}` : ""}`;
  }
  if (plNewNameEl) plNewNameEl.value = "";
  playlistModalEl.classList.remove("hidden");
  syncOverlayInert();
  if (plNewNameEl) plNewNameEl.focus();

  if (!libraryPlaylists.length) {
    plModalListEl.innerHTML = `<div class="sidebar-muted">${escapeHtml(t("plModal.loading"))}</div>`;
    libraryLiveLoaded = false;
    await loadLibrary(true);
  }
  renderPlaylistModalList();
}

function renderPlaylistModalList() {
  if (!plModalListEl) return;
  if (!libraryPlaylists.length) {
    plModalListEl.innerHTML = `<div class="sidebar-muted">${escapeHtml(t("plModal.empty"))}</div>`;
    return;
  }
  plModalListEl.innerHTML = libraryPlaylists
    .map(
      (pl) => `
      <button type="button" class="pl-modal-item" data-pl-id="${escapeHtml(pl.id)}" data-pl-name="${escapeHtml(pl.name)}">
        ${
          pl.artwork
            ? `<img class="pl-modal-art" src="${escapeHtml(pl.artwork)}" alt="" />`
            : `<span class="pl-modal-art pl-modal-ph"><svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2"><path d="M9 18V5l11-2v13"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="17.5" cy="16" r="2.5"/></svg></span>`
        }
        <span class="pl-modal-name">${escapeHtml(pl.name)}</span>
      </button>`
    )
    .join("");

  plModalListEl.querySelectorAll(".pl-modal-item").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const target = pendingPlaylistTrack;
      const plId = btn.dataset.plId;
      const plName = btn.dataset.plName;
      closePlaylistModal();
      if (!target || !plId) return;
      try {
        await rpc("addToPlaylist", {
          playlistId: plId,
          id: target.id,
          catalogId: target.catalogId || "",
          type: target.type || "songs",
        });
        invalidateCollectionCache(plId);
        showToast(t("toast.addedToPlaylist", { name: plName }));
        if (lastDetailData && lastDetailData.id === plId && currentView === "detail") {
          openCollection(lastDetailData.type || "library-playlists", plId, true);
        }
      } catch (err) {
        showToast(err && err.message ? err.message : t("toast.addToPlaylistFailed"), true);
      }
    });
  });
}

document.getElementById("btn-close-pl-modal").addEventListener("click", closePlaylistModal);
playlistModalEl.addEventListener("click", (e) => {
  if (e.target === playlistModalEl) closePlaylistModal();
});
document.getElementById("btn-pl-create").addEventListener("click", async () => {
  const name = (plNewNameEl.value || "").trim();
  const target = pendingPlaylistTrack;
  if (!name) {
    showToast(t("toast.enterPlaylistName"), true);
    plNewNameEl.focus();
    return;
  }
  closePlaylistModal();
  try {
    await rpc("createPlaylist", {
      name,
      trackId: target ? target.id : "",
      catalogId: target ? target.catalogId || "" : "",
      trackType: target ? target.type || "songs" : "songs",
    });
    showToast(t("toast.createdPlaylist", { name }));
    libraryLiveLoaded = false;
    loadLibrary(true);
  } catch (err) {
    showToast(err && err.message ? err.message : t("toast.createPlaylistFailed"), true);
  }
});

document.addEventListener("click", (e) => {
  if (actionMenuEl && !actionMenuEl.classList.contains("hidden") && !actionMenuEl.contains(e.target)) {
    closeActionMenu();
  }
  if (typeof closeAudioDeviceMenu === "function" && audioDeviceMenuEl && !audioDeviceMenuEl.classList.contains("hidden") && !audioDeviceMenuEl.contains(e.target)) {
    closeAudioDeviceMenu();
  }
});
function isTypingElement(node) {
  if (!node) return false;
  const tag = String(node.tagName || "").toUpperCase();
  if (tag === "TEXTAREA" || tag === "SELECT" || Boolean(node.isContentEditable)) return true;
  if (tag === "INPUT") {
    const nonTyping = new Set(["range", "checkbox", "radio", "color", "file", "button", "submit", "reset"]);
    return !nonTyping.has(String(node.type || "text").toLowerCase());
  }
  return false;
}

let miniVolHudTimer = 0;
function showMiniVolumeHud(pct) {
  if (!el.miniVolHud || !isMiniMode) return;
  el.miniVolHud.textContent = pct === 0 ? "🔇 0%" : `🔊 ${pct}%`;
  el.miniVolHud.classList.remove("hidden");
  clearTimeout(miniVolHudTimer);
  miniVolHudTimer = setTimeout(() => {
    if (el.miniVolHud) el.miniVolHud.classList.add("hidden");
  }, 1100);
}

function adjustVolumeBy(deltaPct, flashMiniHud = false) {
  if (!el.volumeSlider) return;
  const cur = Number(el.volumeSlider.value || 0);
  const next = Math.max(0, Math.min(100, Math.round(cur + deltaPct)));
  el.volumeSlider.value = String(next);
  updateVolumeUi(next);
  if (flashMiniHud) showMiniVolumeHud(next);
  rpc("setVolume", { volume: next / 100 }).catch(console.error);
}

function seekByDelta(deltaSec) {
  if (!lastDurationValid()) return;
  const now = performance.now();
  const cur = engineState.playing ? lastPosSec + (now - lastSyncAt) / 1000 : lastPosSec;
  const target = Math.max(0, Math.min(lastDurSec, cur + deltaSec));
  lastPosSec = target;
  lastSyncAt = now;
  ignoreRemoteTimeUntil = now + 900;
  renderPlaybackFrame();
  syncDiscordPresence(true);
  rpc("seek", { sec: target }).catch(console.error);
}

function isInteractiveControlForSpace(node) {
  if (!node || !node.tagName) return false;
  const tag = String(node.tagName).toUpperCase();
  if (tag === "BUTTON" || tag === "A" || tag === "SUMMARY" || tag === "SELECT" || tag === "TEXTAREA") return true;
  if (tag === "INPUT") return true;
  return Boolean(node.closest && node.closest("[role='button'], [role='tab'], [role='menuitem'], [role='checkbox'], [role='switch']"));
}

function isRangeOrMenuControl(node) {
  if (!node || !node.tagName) return false;
  const tag = String(node.tagName).toUpperCase();
  if (tag === "SELECT") return true;
  if (tag === "INPUT" && String(node.type || "").toLowerCase() === "range") return true;
  return Boolean(node.closest && node.closest("[role='menu'], [role='tablist']"));
}

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") {
    const devMenuWasOpen = audioDeviceMenuEl && !audioDeviceMenuEl.classList.contains("hidden");
    const actionMenuWasOpen = actionMenuEl && !actionMenuEl.classList.contains("hidden");
    const plModalWasOpen = playlistModalEl && !playlistModalEl.classList.contains("hidden");
    if (devMenuWasOpen || actionMenuWasOpen || plModalWasOpen) {
      if (actionMenuWasOpen) closeActionMenu();
      if (plModalWasOpen) closePlaylistModal();
      if (devMenuWasOpen) closeAudioDeviceMenu();
      return;
    }
    if (cinemaOpen) {
      toggleCinema(false);
    } else if (immersiveOpen) {
      toggleImmersive(false);
    }
    return;
  }

  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    if (isMiniMode) setMiniMode(false);
    if (cinemaOpen) toggleCinema(false, true);
    if (el.searchInput) {
      el.searchInput.focus();
      el.searchInput.select();
    }
    return;
  }

  if (isTypingElement(document.activeElement) || e.altKey) return;

  if (e.key === "/" && !e.ctrlKey && !e.metaKey) {
    e.preventDefault();
    if (isMiniMode) setMiniMode(false);
    if (cinemaOpen) toggleCinema(false, true);
    if (el.searchInput) {
      el.searchInput.focus();
      el.searchInput.select();
    }
    return;
  }

  if (e.code === "Space" && !e.ctrlKey && !e.metaKey) {
    if (isInteractiveControlForSpace(document.activeElement)) return;
    e.preventDefault();
    rpc("togglePlay").catch(console.error);
    return;
  }

  if (e.key === "ArrowLeft") {
    if (isRangeOrMenuControl(document.activeElement)) return;
    e.preventDefault();
    if (e.ctrlKey || e.metaKey) {
      rpc("previous").catch(console.error);
    } else {
      seekByDelta(-5);
    }
    return;
  }

  if (e.key === "ArrowRight") {
    if (isRangeOrMenuControl(document.activeElement)) return;
    e.preventDefault();
    if (e.ctrlKey || e.metaKey) {
      rpc("next").catch(console.error);
    } else {
      seekByDelta(5);
    }
    return;
  }

  if (e.key === "ArrowUp" && (e.ctrlKey || e.metaKey || isMiniMode || immersiveOpen || cinemaOpen)) {
    if (isRangeOrMenuControl(document.activeElement)) return;
    e.preventDefault();
    adjustVolumeBy(5, isMiniMode);
    return;
  }

  if (e.key === "ArrowDown" && (e.ctrlKey || e.metaKey || isMiniMode || immersiveOpen || cinemaOpen)) {
    if (isRangeOrMenuControl(document.activeElement)) return;
    e.preventDefault();
    adjustVolumeBy(-5, isMiniMode);
    return;
  }

  const lower = e.key.toLowerCase();
  if (lower === "m" && !e.ctrlKey && !e.metaKey) {
    e.preventDefault();
    if (el.btnVolMute) el.btnVolMute.click();
    return;
  }

  if (lower === "l" && !e.ctrlKey && !e.metaKey && !isMiniMode) {
    e.preventDefault();
    if (cinemaOpen) {
      toggleCinema(false);
    } else {
      toggleImmersive();
    }
  }
});

// Window & Mini Mode Controls
document.getElementById("btn-min").addEventListener("click", () => appWindow.minimize());
document.getElementById("btn-max").addEventListener("click", () => appWindow.toggleMaximize());
document.getElementById("btn-close").addEventListener("click", () => appWindow.close());
document.getElementById("btn-lossless").addEventListener("click", () => {
  invoke("open_official_lossless").catch(console.error);
});

// Make all non-interactive regions of the titlebar, sidebar brand header, mini player, and cinema topbar draggable
for (const selector of [".titlebar", ".brand-header", "#mini-player", ".cinema-topbar"]) {
  const region = document.querySelector(selector);
  if (!region) continue;
  region.addEventListener("mousedown", (e) => {
    if (e.button !== 0 || e.detail > 1) return;
    if (e.target.closest("button, input, a, .search-pill, .mini-actions, .cinema-handle, .cinema-topbar-right")) return;
    appWindow.startDragging().catch(() => {});
  });
}

const miniPlayerEl = document.getElementById("mini-player");

function updateMiniScale() {
  if (!miniPlayerEl) return;
  if (!isMiniMode) {
    miniPlayerEl.style.zoom = "";
    document.documentElement.style.setProperty("--mini-scale", "1");
    return;
  }
  const scale = Math.max(0.8, Math.min(1.5, window.innerHeight / 152));
  miniPlayerEl.style.zoom = scale.toFixed(4);
  document.documentElement.style.setProperty("--mini-scale", scale.toFixed(4));
}

window.addEventListener("resize", updateMiniScale);

async function setMiniMode(enabled) {
  if (enabled && cinemaOpen && typeof toggleCinema === "function") {
    toggleCinema(false, true);
  }
  isMiniMode = enabled;
  document.body.classList.toggle("mini-mode", enabled);
  lastRenderedMiniPct = "";
  lastRenderedCurText = "";
  lastRenderedTotText = "";
  lastRenderedSliderVal = "";
  if (typeof renderPlaybackFrame === "function") renderPlaybackFrame();
  await invoke("set_mini_mode", {
    enabled,
    alwaysOnTop: Boolean(settings.miniOnTop),
    translucentWindow: getMiniThemeMode() !== "default",
    gaussianBlur: getMiniThemeMode() === "gaussian",
    capsuleShape: getMiniShape() === "capsule",
    isLight: settings.theme === "light",
  }).catch(console.error);
  updateMiniScale();
}

document.getElementById("btn-mini").addEventListener("click", () => setMiniMode(true));
document.getElementById("btn-mini-expand").addEventListener("click", () => setMiniMode(false));
el.btnMiniPin.addEventListener("click", () => {
  settings.miniOnTop = !settings.miniOnTop;
  saveSettings();
  applySettings();
  if (isMiniMode) {
    invoke("set_always_on_top", { alwaysOnTop: settings.miniOnTop }).catch(console.error);
  }
});

if (el.btnMiniLyrics) {
  el.btnMiniLyrics.addEventListener("click", () => {
    settings.miniLyrics = !settings.miniLyrics;
    saveSettings();
    applySettings();
    syncMiniSubtitle();
  });
}

if (el.btnReloadEngine) {
  el.btnReloadEngine.addEventListener("click", () => reloadEngine());
}

if (miniPlayerEl) {
  miniPlayerEl.addEventListener(
    "wheel",
    (e) => {
      if (!isMiniMode || !e.deltaY) return;
      e.preventDefault();
      adjustVolumeBy(e.deltaY < 0 ? 5 : -5, true);
    },
    { passive: false }
  );
}

const volWrapEl = document.querySelector(".vol-wrap");
if (volWrapEl) {
  volWrapEl.addEventListener(
    "wheel",
    (e) => {
      if (!e.deltaY) return;
      e.preventDefault();
      adjustVolumeBy(e.deltaY < 0 ? 5 : -5, false);
    },
    { passive: false }
  );
}

document.getElementById("btn-auth").addEventListener("click", () => {
  awaitingLogin = true;
  invoke("set_engine_visible", { visible: true }).catch(console.error);
});

if (el.btnLogout) {
  el.btnLogout.addEventListener("click", async () => {
    const confirmed = await confirmDestructiveAction({
      title: t("confirm.logoutTitle"),
      body: t("confirm.logoutBody"),
      confirmLabel: t("confirm.logoutConfirm"),
    });
    if (!confirmed) return;
    el.btnLogout.disabled = true;
    try {
      await rpc("signOut");
      try {
        localStorage.removeItem("nyx_cache_home");
        localStorage.removeItem("nyx_cache_library");
        localStorage.removeItem("nyx_cache_profile");
        localStorage.removeItem("nyx_cache_recent_tracks");
      } catch (_) {}
      engineState.authorized = false;
      engineState.playing = false;
      engineState.nowPlaying = null;
      cachedProfile = { name: "", avatar: "" };
      libraryPlaylists = [];
      recentTracks = [];
      hasCachedHome = false;
      homeLiveLoaded = false;
      homeLoadedAuthed = false;
      libraryLiveLoaded = false;
      lastAlbumsCount = 0;
      lastSongsCount = 0;

      el.authDot.classList.remove("ok");
      el.authLabel.textContent = t("set.auth.signInPrompt");
      el.btnLogout.classList.add("hidden");
      el.sidebarPlaylists.innerHTML = `<div class="sidebar-muted">${escapeHtml(t("nav.loginPlaylists"))}</div>`;
      el.libAlbumsGrid.innerHTML = "";
      el.libSongsList.innerHTML = "";
      el.libAlbumsCount.textContent = t("lib.albumsCount", { count: 0 });
      el.libSongsCount.textContent = t("lib.songsCount", { count: 0 });
      if (typeof renderRecentTracks === "function") renderRecentTracks();
      renderUserPill();
      syncDiscordPresence(true);
      showToast(t("toast.signedOut"));
    } catch (err) {
      showToast(t("toast.signOutFailed"), true);
      console.error(err);
    } finally {
      el.btnLogout.disabled = false;
    }
  });
}

el.userPill.addEventListener("click", () => {
  switchView("settings");
});

// View Navigation
function setStageScrollInstant(y) {
  if (!el.stage) return;
  const prev = el.stage.style.scrollBehavior;
  el.stage.style.scrollBehavior = "auto";
  el.stage.scrollTop = Math.max(0, Number(y) || 0);
  el.stage.style.scrollBehavior = prev;
}

function captureCurrentViewEntry() {
  const scrollTop = el.stage ? el.stage.scrollTop : 0;
  if (currentView === "detail") {
    if (currentDetailMode === "artist" && lastArtistData) {
      return { view: "detail", mode: "artist", data: lastArtistData, scrollTop };
    }
    if (currentDetailMode === "collection" && lastDetailData) {
      return { view: "detail", mode: "collection", data: lastDetailData, scrollTop };
    }
  }
  return { view: currentView, scrollTop };
}

function getCurrentStageTitle() {
  switch (currentView) {
    case "detail":
      if (currentDetailMode === "artist" && lastArtistData && lastArtistData.name) return lastArtistData.name;
      if (lastDetailData && lastDetailData.name) return lastDetailData.name;
      return "";
    case "charts":
      return t("page.charts");
    case "search":
      return lastSearchTerm ? t("search.sub", { term: lastSearchTerm }) : t("page.search");
    case "library-albums":
      return t("page.libAlbums");
    case "library-songs":
      return t("page.libSongs");
    case "recent":
      return t("page.recent");
    case "settings":
      return t("page.settings");
    case "home":
      return t("page.home");
    default:
      return "";
  }
}

function updateTitlebarScrollTitle() {
  if (!el.titlebarNowPlaying || !el.titlebarSongTitle) return;
  const scrolled = el.stage ? el.stage.scrollTop > 72 : false;
  const title = !immersiveOpen && scrolled ? getCurrentStageTitle() : "";
  if (title) {
    if (el.titlebarSongTitle.textContent !== title) {
      el.titlebarSongTitle.textContent = title;
    }
    el.titlebarNowPlaying.classList.add("visible");
  } else {
    el.titlebarNowPlaying.classList.remove("visible");
  }
}

if (el.stage) {
  el.stage.addEventListener("scroll", updateTitlebarScrollTitle, { passive: true });
}

function switchView(viewName, pushHistory = true, forcePushDetail = false, skipEnterAnim = false, restoreScrollTop = 0) {
  if (pushHistory && (currentView !== viewName || (forcePushDetail && currentView === "detail"))) {
    viewHistory.push(captureCurrentViewEntry());
  }
  const prevSection = document.getElementById(`view-${currentView}`);
  if (prevSection && currentView !== "detail") {
    prevSection.classList.add("cards-settled");
  }
  currentView = viewName;
  el.btnBack.disabled = viewHistory.length === 0;
  document.querySelectorAll(".nav-item").forEach((n) => {
    const isAct = n.dataset.view === viewName;
    n.classList.toggle("active", isAct);
    if (isAct) {
      n.setAttribute("aria-current", "page");
    } else {
      n.removeAttribute("aria-current");
    }
  });
  document.querySelectorAll(".view").forEach((v) => {
    v.classList.remove("active", "no-enter-anim");
  });
  const target = document.getElementById(`view-${viewName}`);
  if (target) {
    if (skipEnterAnim) target.classList.add("no-enter-anim");
    target.classList.add("active");
  }
  setStageScrollInstant(restoreScrollTop);
  if (viewName !== "detail") detailLoadSeq++;
  if (
    (cinemaOpen ||
      (el.cinemaOverlay && el.cinemaOverlay.classList.contains("open")) ||
      document.body.classList.contains("cinema-open")) &&
    typeof toggleCinema === "function"
  ) {
    toggleCinema(false, true);
  }
  if (typeof resetImmersiveTransitionState === "function") resetImmersiveTransitionState();
  el.immersive.classList.remove("open", "morphing", "closing");
  document.body.classList.remove("immersive-open");
  immersiveOpen = false;
  syncOverlayInert();
  if (viewName === "search" && !lastSearchTerm && el.searchContent && !el.searchContent.innerHTML.trim()) {
    el.searchContent.innerHTML = `<div class="skeleton-hint">${escapeHtml(t("search.idleHint"))}</div>`;
  }
  if (viewName === "recent" && typeof refreshRecentTracks === "function") {
    refreshRecentTracks();
  }
  updateTitlebarScrollTitle();
  refreshAllSegmentedPills(false);
  if (typeof ensureTickLoop === "function") ensureTickLoop();
}

el.btnBack.addEventListener("click", () => {
  const prev = viewHistory.pop();
  if (!prev) return;
  let returnMorph = null;
  if (currentView === "detail") {
    const heroArt = el.detailContent.querySelector(".detail-art, .artist-avatar-wrap");
    const activeId =
      currentDetailMode === "artist"
        ? (lastArtistData && lastArtistData.id) || ""
        : (lastDetailData && lastDetailData.id) || "";
    if (heroArt && activeId) {
      const imgNode = heroArt.tagName === "IMG" ? heroArt : heroArt.querySelector("img");
      returnMorph = {
        id: activeId,
        rect: heroArt.getBoundingClientRect(),
        radius: getComputedStyle(heroArt).borderRadius,
        shadow: getComputedStyle(heroArt).boxShadow,
        src: imgNode ? imgNode.src : "",
      };
    }
  }
  const prevView = typeof prev === "string" ? prev : prev.view;
  const prevScroll = typeof prev === "object" ? Number(prev.scrollTop || 0) : 0;
  if (typeof prev === "object" && prev.view === "detail") {
    switchView("detail", false, false, true, prevScroll);
    if (prev.mode === "artist" && prev.data) {
      renderArtistDetail(prev.data);
    } else if (prev.mode === "collection" && prev.data) {
      renderDetailData(prev.data);
    }
    setStageScrollInstant(prevScroll);
  } else if (prevView) {
    switchView(prevView, false, false, true, prevScroll);
    if (returnMorph && returnMorph.id && returnMorph.src) {
      const activeSection = document.getElementById(`view-${prevView}`);
      const cards = activeSection ? activeSection.querySelectorAll(".media-card") : [];
      for (const card of cards) {
        if (card.dataset.id === returnMorph.id) {
          const targetArt = card.querySelector(".card-art-wrap");
          if (targetArt) {
            const tr = targetArt.getBoundingClientRect();
            if (tr.width > 0 && tr.bottom > 0 && tr.top < window.innerHeight) {
              nyxFlyArtwork(returnMorph.rect, returnMorph.radius, targetArt, returnMorph.src, 340, NYX_SPRING, returnMorph.shadow);
            }
          }
          break;
        }
      }
    }
  }
});

document.querySelectorAll(".nav-item[data-view]").forEach((btn) => {
  btn.addEventListener("click", () => {
    const view = btn.dataset.view;
    switchView(view);
    if (view === "search" && !lastSearchTerm && el.searchInput) {
      el.searchInput.focus();
    }
  });
});

// Immersive Overlay with Continuity Sheet & 1:1 Cover Morph
let immersiveOpen = false;
let immAnimToken = 0;
let immMorphTimer = 0;

function resetImmersiveTransitionState() {
  if (immMorphTimer) {
    clearTimeout(immMorphTimer);
    immMorphTimer = 0;
  }
  const dockCover = document.querySelector(".dock-cover-box");
  const immCover = document.querySelector(".imm-cover-wrap");
  const immTopbar = el.immersive ? el.immersive.querySelector(".immersive-topbar") : null;
  const immRight = el.immersive ? el.immersive.querySelector(".imm-right") : null;
  const immMetaNodes = [el.immTitle, el.immArtist, el.immAlbum, immActionsEl].filter(Boolean);

  cancelAllArtworkFlyers();
  if (dockCover) dockCover.style.visibility = "";
  if (immCover) immCover.style.visibility = "";
  if (el.immersive) el.immersive.classList.remove("morphing", "closing");
  [el.immersive, immTopbar, immRight, ...immMetaNodes].forEach((node) => {
    if (node) node.getAnimations().forEach((a) => a.cancel());
  });
}

function toggleImmersive(forceState) {
  const next = typeof forceState === "boolean" ? forceState : !immersiveOpen;
  if (next === immersiveOpen && !el.immersive.classList.contains("morphing")) return;
  const tok = ++immAnimToken;
  immersiveOpen = next;

  const pageFrame = document.querySelector(".page-frame");
  const capsule = document.querySelector(".playbar-capsule");
  const dockCover = document.querySelector(".dock-cover-box");
  const immCover = document.querySelector(".imm-cover-wrap");
  const immTopbar = el.immersive.querySelector(".immersive-topbar");
  const immRight = el.immersive.querySelector(".imm-right");
  const immMetaNodes = [el.immTitle, el.immArtist, el.immAlbum, immActionsEl].filter(Boolean);

  resetImmersiveTransitionState();

  if (next) {
    lastImmersiveTrigger = document.activeElement;
    if (!cinemaOpen && immRightEl && immBodyEl && immRightEl.parentElement !== immBodyEl) {
      immBodyEl.appendChild(immRightEl);
    }
    const immRightLive = el.immersive.querySelector(".imm-right") || immRight;
    const dockRect = dockCover ? dockCover.getBoundingClientRect() : null;
    const dockRadius = dockCover ? getComputedStyle(dockCover).borderRadius : "10px";
    const dockShadow = dockCover ? getComputedStyle(dockCover).boxShadow : "none";

    el.immersive.classList.add("open", "morphing");
    document.body.classList.add("immersive-open");
    syncOverlayInert();
    if (el.btnLyrics) el.btnLyrics.setAttribute("aria-pressed", "true");
    void el.immersive.offsetHeight;
    renderPlaybackFrame();
    updateLyricScrollTarget(true);
    updateTitlebarScrollTitle();
    refreshAllSegmentedPills(false);
    if (typeof ensureTickLoop === "function") ensureTickLoop();

    // Measure immCover target rect & launch artwork flight BEFORE applying sheetAnim transform so landing is pixel-exact!
    if (dockRect && immCover && currentArt) {
      nyxFlyArtwork(dockRect, dockRadius, immCover, currentArt, 400, NYX_SPRING, dockShadow);
    }

    const totalDur = nyxDur(380);
    let openDone = false;
    const finishOpen = () => {
      if (openDone) return;
      openDone = true;
      if (immMorphTimer) {
        clearTimeout(immMorphTimer);
        immMorphTimer = 0;
      }
      if (tok !== immAnimToken) return;
      el.immersive.classList.remove("morphing", "closing");
      [el.immersive, immTopbar, ...immMetaNodes, immRightLive].forEach((node) => {
        if (node) node.getAnimations().forEach((a) => a.cancel());
      });
      void el.immersive.offsetHeight;
    };

    // Single unified GPU opacity + pure translation layer (no scale() that causes Chromium text re-rasterization flash on settle)
    const sheetAnim = el.immersive.animate(
      [
        { opacity: 0.001, transform: "translate3d(0, 16px, 0)" },
        { opacity: 0.999, transform: "translate3d(0, 0, 0)" },
      ],
      { duration: totalDur, easing: NYX_SPRING }
    );
    sheetAnim.onfinish = finishOpen;
    sheetAnim.oncancel = finishOpen;
    immMorphTimer = setTimeout(finishOpen, totalDur + 120);
  } else {
    const immRect = immCover ? immCover.getBoundingClientRect() : null;
    const immRadius = immCover ? getComputedStyle(immCover).borderRadius : "18px";
    const immShadow = immCover ? getComputedStyle(immCover).boxShadow : "none";

    el.immersive.classList.add("morphing", "closing");
    updateTitlebarScrollTitle();

    const totalDur = nyxDur(300);

    if (immRect && dockCover && currentArt) {
      if (immCover) immCover.style.visibility = "hidden";
      nyxFlyArtwork(immRect, immRadius, dockCover, currentArt, 320, NYX_SPRING, immShadow);
    }

    let closeDone = false;
    const finishClose = () => {
      if (closeDone) return;
      closeDone = true;
      if (immMorphTimer) {
        clearTimeout(immMorphTimer);
        immMorphTimer = 0;
      }
      if (tok !== immAnimToken) return;
      if (immCover) immCover.style.visibility = "";
      el.immersive.classList.remove("open", "morphing", "closing");
      document.body.classList.remove("immersive-open");
      syncOverlayInert();
      if (el.btnLyrics) el.btnLyrics.setAttribute("aria-pressed", "false");
      if (!cinemaOpen && lastImmersiveTrigger && document.contains(lastImmersiveTrigger) && typeof lastImmersiveTrigger.focus === "function") {
        try { lastImmersiveTrigger.focus({ preventScroll: true }); } catch (_) {}
      }
      lastImmersiveTrigger = null;
      [el.immersive, immTopbar, ...immMetaNodes, immRight].forEach((node) => {
        if (node) node.getAnimations().forEach((a) => a.cancel());
      });
      if (typeof ensureTickLoop === "function") ensureTickLoop();
    };

    const sheetAnim = el.immersive.animate(
      [
        { opacity: 0.999, transform: "translate3d(0, 0, 0)" },
        { opacity: 0, transform: "translate3d(0, 16px, 0)" },
      ],
      { duration: totalDur, easing: NYX_SPRING, fill: "forwards" }
    );
    sheetAnim.onfinish = () => {
      finishClose();
      sheetAnim.cancel();
    };
    immMorphTimer = setTimeout(() => {
      finishClose();
      try {
        sheetAnim.cancel();
      } catch (_) {}
    }, totalDur + 120);
  }
}

// Full-Window Cinema Player Overlay (Edge-to-Edge Apple Music Fullscreen Style + Fluid Continuity)
const NYX_CINEMA_EASE = "cubic-bezier(0.32, 0.72, 0, 1)";
let cinemaOpen = false;
let cinemaRightCollapsed = false;
let cinemaRightAnimToken = 0;
let cinemaAnimToken = 0;
let cinemaMorphTimer = 0;
let cinemaOpenedFromImmersive = false;
const immBodyEl = document.querySelector(".immersive-body");
const immRightEl = document.querySelector(".imm-right");

function resetCinemaRightCollapseState() {
  const cinemaLeft = el.cinemaOverlay ? el.cinemaOverlay.querySelector(".cinema-left") : null;
  if (cinemaLeft) cinemaLeft.getAnimations().forEach((a) => a.cancel());
  if (el.cinemaRightSlot) {
    el.cinemaRightSlot.getAnimations().forEach((a) => a.cancel());
    el.cinemaRightSlot.style.position = "";
    el.cinemaRightSlot.style.left = "";
    el.cinemaRightSlot.style.top = "";
    el.cinemaRightSlot.style.width = "";
    el.cinemaRightSlot.style.height = "";
    el.cinemaRightSlot.style.pointerEvents = "";
  }
  if (el.cinemaOverlay) el.cinemaOverlay.classList.remove("right-collapsing");
}

function setCinemaRightCollapsed(collapsed, animate = true) {
  if (!el.cinemaOverlay) return;
  const next = Boolean(collapsed);
  if (next === cinemaRightCollapsed && !el.cinemaOverlay.classList.contains("right-collapsing")) {
    syncCinemaPaneButtons();
    return;
  }
  const rTok = ++cinemaRightAnimToken;
  cinemaRightCollapsed = next;
  syncCinemaPaneButtons();

  const cinemaLeft = el.cinemaOverlay.querySelector(".cinema-left");
  resetCinemaRightCollapseState();

  if (!animate || !cinemaOpen || !cinemaLeft || !el.cinemaRightSlot) {
    el.cinemaOverlay.classList.toggle("right-collapsed", next);
    if (!next) updateLyricScrollTarget(true);
    if (typeof ensureTickLoop === "function") ensureTickLoop();
    return;
  }

  const leftFirst = cinemaLeft.getBoundingClientRect();

  if (next) {
    const rightRect = el.cinemaRightSlot.getBoundingClientRect();
    el.cinemaOverlay.classList.add("right-collapsed", "right-collapsing");
    el.cinemaRightSlot.style.position = "fixed";
    el.cinemaRightSlot.style.left = `${rightRect.left}px`;
    el.cinemaRightSlot.style.top = `${rightRect.top}px`;
    el.cinemaRightSlot.style.width = `${rightRect.width}px`;
    el.cinemaRightSlot.style.height = `${rightRect.height}px`;
    el.cinemaRightSlot.style.pointerEvents = "none";

    const leftLast = cinemaLeft.getBoundingClientRect();
    const dx = leftFirst.left - leftLast.left;
    if (Math.abs(dx) > 0.5) {
      cinemaLeft.animate(
        [{ transform: `translate3d(${dx.toFixed(1)}px, 0, 0)` }, { transform: "translate3d(0, 0, 0)" }],
        { duration: nyxDur(460), easing: NYX_CINEMA_EASE, fill: "backwards" }
      );
    }

    const fadeDur = nyxDur(260);
    const fadeOut = el.cinemaRightSlot.animate(
      [
        { opacity: 1, transform: "translate3d(0, 0, 0)" },
        { opacity: 0, transform: "translate3d(28px, 0, 0)" },
      ],
      { duration: fadeDur, easing: "ease-out", fill: "forwards" }
    );
    let fadeDone = false;
    const finishCollapse = () => {
      if (fadeDone) return;
      fadeDone = true;
      if (rTok !== cinemaRightAnimToken) return;
      el.cinemaOverlay.classList.remove("right-collapsing");
      el.cinemaRightSlot.style.position = "";
      el.cinemaRightSlot.style.left = "";
      el.cinemaRightSlot.style.top = "";
      el.cinemaRightSlot.style.width = "";
      el.cinemaRightSlot.style.height = "";
      el.cinemaRightSlot.style.pointerEvents = "";
      try {
        fadeOut.cancel();
      } catch (_) {}
      if (typeof ensureTickLoop === "function") ensureTickLoop();
    };
    fadeOut.onfinish = finishCollapse;
    fadeOut.oncancel = finishCollapse;
    setTimeout(finishCollapse, fadeDur + 120);
  } else {
    el.cinemaOverlay.classList.remove("right-collapsed", "right-collapsing");
    const leftLast = cinemaLeft.getBoundingClientRect();
    const dx = leftFirst.left - leftLast.left;
    if (Math.abs(dx) > 0.5) {
      cinemaLeft.animate(
        [{ transform: `translate3d(${dx.toFixed(1)}px, 0, 0)` }, { transform: "translate3d(0, 0, 0)" }],
        { duration: nyxDur(460), easing: NYX_CINEMA_EASE, fill: "backwards" }
      );
    }
    el.cinemaRightSlot.animate(
      [
        { opacity: 0.001, transform: "translate3d(28px, 0, 0)" },
        { opacity: 1, transform: "translate3d(0, 0, 0)" },
      ],
      { duration: nyxDur(360), delay: nyxDur(80), easing: NYX_CINEMA_EASE, fill: "backwards" }
    );
    updateLyricScrollTarget(true);
    if (typeof ensureTickLoop === "function") ensureTickLoop();
  }
}

const audioDeviceMenuEl = document.getElementById("audio-device-menu");
let audioDeviceMenuCloseToken = 0;

function audioDeviceIconSvg(kind) {
  if (kind === "headphones") {
    return `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M4 13v-1a8 8 0 0 1 16 0v1"/><rect x="3" y="13" width="4" height="7" rx="2"/><rect x="17" y="13" width="4" height="7" rx="2"/></svg>`;
  }
  if (kind === "display") {
    return `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="4" width="18" height="12" rx="2"/><line x1="8" y1="20" x2="16" y2="20"/><line x1="12" y1="16" x2="12" y2="20"/></svg>`;
  }
  return `<svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="3" width="16" height="18" rx="3"/><circle cx="12" cy="14" r="3.5"/><circle cx="12" cy="7.2" r="1" fill="currentColor" stroke="none"/></svg>`;
}

function applyCinemaDeviceUi(info) {
  const labelEl = document.getElementById("cinema-device-label");
  const icoSpeaker = document.getElementById("cinema-dev-ico-speaker");
  const icoHeadphones = document.getElementById("cinema-dev-ico-headphones");
  const icoDisplay = document.getElementById("cinema-dev-ico-display");
  if (!labelEl) return;
  const name = info && info.name ? String(info.name).trim() : "";
  const kind = info && info.kind ? String(info.kind) : "speaker";
  labelEl.textContent = name || t("cinema.deviceFallback");
  if (icoSpeaker) icoSpeaker.classList.toggle("hidden", kind !== "speaker");
  if (icoHeadphones) icoHeadphones.classList.toggle("hidden", kind !== "headphones");
  if (icoDisplay) icoDisplay.classList.toggle("hidden", kind !== "display");
}

function closeAudioDeviceMenu(instant = false) {
  if (!audioDeviceMenuEl || audioDeviceMenuEl.classList.contains("hidden")) return;
  const tok = ++audioDeviceMenuCloseToken;
  audioDeviceMenuEl.getAnimations().forEach((a) => a.cancel());
  if (instant) {
    audioDeviceMenuEl.classList.add("hidden");
    return;
  }
  const closeDur = nyxDur(150);
  const anim = audioDeviceMenuEl.animate(
    [
      { opacity: 1, transform: "scale(1) translate3d(0, 0, 0)" },
      { opacity: 0, transform: "scale(0.94) translate3d(0, 6px, 0)" },
    ],
    { duration: closeDur, easing: "ease-out", fill: "forwards" }
  );
  let done = false;
  const finish = () => {
    if (done) return;
    done = true;
    if (tok === audioDeviceMenuCloseToken) {
      audioDeviceMenuEl.classList.add("hidden");
    }
    try {
      anim.cancel();
    } catch (_) {}
  };
  anim.onfinish = finish;
  setTimeout(finish, closeDur + 100);
}

async function openAudioDeviceMenu(anchorBtn) {
  if (!audioDeviceMenuEl || !anchorBtn) return;
  if (!audioDeviceMenuEl.classList.contains("hidden")) {
    closeAudioDeviceMenu();
    return;
  }
  closeActionMenu(true);
  ++audioDeviceMenuCloseToken;

  let devices = [];
  try {
    devices = (await invoke("list_audio_output_devices")) || [];
  } catch (_) {
    devices = [];
  }

  const headHtml = `<div class="audio-device-menu-head">${escapeHtml(t("cinema.deviceMenuTitle"))}</div>`;
  const rowsHtml = devices.length
    ? devices
        .map((dev) => {
          const label = dev.name || t("cinema.deviceFallback");
          const checkHtml = dev.isDefault
            ? `<span class="audio-device-item-check"><svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg></span>`
            : "";
          return `
          <button type="button" class="audio-device-item ${dev.isDefault ? "active" : ""}" data-dev-id="${escapeHtml(dev.id)}" data-dev-name="${escapeHtml(label)}" data-dev-kind="${escapeHtml(dev.kind || "speaker")}">
            <span class="audio-device-item-ico">${audioDeviceIconSvg(dev.kind)}</span>
            <span class="audio-device-item-name">${escapeHtml(label)}</span>
            ${checkHtml}
          </button>`;
        })
        .join("")
    : `<div class="sidebar-muted">${escapeHtml(t("cinema.deviceEmpty"))}</div>`;

  audioDeviceMenuEl.innerHTML = headHtml + rowsHtml;
  const rect = anchorBtn.getBoundingClientRect();
  const menuW = 286;
  const left = Math.max(12, Math.min(window.innerWidth - menuW - 12, rect.left));
  const bottom = Math.max(12, window.innerHeight - rect.top + 8);
  audioDeviceMenuEl.style.left = `${left}px`;
  audioDeviceMenuEl.style.top = "";
  audioDeviceMenuEl.style.bottom = `${bottom}px`;
  audioDeviceMenuEl.style.transformOrigin = "bottom left";

  audioDeviceMenuEl.getAnimations().forEach((a) => a.cancel());
  audioDeviceMenuEl.classList.remove("hidden");
  const openAnim = audioDeviceMenuEl.animate(
    [
      { opacity: 0.001, transform: "scale(0.92) translate3d(0, 8px, 0)" },
      { opacity: 1, transform: "scale(1) translate3d(0, 0, 0)" },
    ],
    { duration: nyxDur(220), easing: NYX_SPRING, fill: "backwards" }
  );
  openAnim.onfinish = () => openAnim.cancel();

  audioDeviceMenuEl.querySelectorAll(".audio-device-item").forEach((itemBtn) => {
    itemBtn.addEventListener("click", async (e) => {
      e.stopPropagation();
      const id = itemBtn.dataset.devId || "";
      const name = itemBtn.dataset.devName || "";
      const kind = itemBtn.dataset.devKind || "speaker";
      closeAudioDeviceMenu();
      if (!id) return;
      try {
        await invoke("set_audio_output_device", { id });
        applyCinemaDeviceUi({ id, name, kind, isDefault: true });
        showToast(t("cinema.deviceSwitched", { name }));
        setTimeout(() => refreshCinemaAudioDevice(), 180);
      } catch (err) {
        showToast((err && err.message) || t("toast.actionFailed"), true);
      }
    });
  });
}

async function refreshCinemaAudioDevice() {
  try {
    const info = await invoke("get_audio_output_device");
    applyCinemaDeviceUi(info);
  } catch (_) {
    const labelEl = document.getElementById("cinema-device-label");
    if (labelEl && !labelEl.textContent.trim()) {
      labelEl.textContent = t("cinema.deviceFallback");
    }
  }
}

window.addEventListener("focus", () => {
  if (cinemaOpen) {
    refreshCinemaAudioDevice();
  } else if (!cinemaMorphTimer) {
    document.body.classList.remove("cinema-open", "cinema-morphing", "cinema-capsule-hidden", "cinema-hide-dock-sources", "cinema-hide-imm-sources");
    if (el.cinemaOverlay) el.cinemaOverlay.classList.remove("open", "morphing", "closing");
    syncOverlayInert();
  }
});

function getTextVisualRect(node) {
  if (!node) return null;
  try {
    if (node.firstChild && node.textContent && node.textContent.trim()) {
      const range = document.createRange();
      range.selectNodeContents(node);
      const r = range.getBoundingClientRect();
      if (r && r.width > 0 && r.height > 0) return r;
    }
  } catch (_) {}
  const fallback = node.getBoundingClientRect();
  return fallback && fallback.width > 0 ? fallback : null;
}

function flipElementFromRect(node, fromRect, {
  duration = 500,
  delay = 0,
  easing = NYX_CINEMA_EASE,
  scaleMode = "center", // "center" | "uniform" | "text" | "lyric-slot"
  fromFontSize = 0,
  toFontSize = 0,
  anchorNode = null,
  fromAnchorRect = null,
  scaleOverride = null,
  opacityFrom = null,
  useVisualText = false,
} = {}) {
  if (!node || !fromRect || fromRect.width <= 0 || fromRect.height <= 0) return null;
  const measureTo = anchorNode || node;
  const toRect = useVisualText ? getTextVisualRect(measureTo) : measureTo.getBoundingClientRect();
  const refFrom = fromAnchorRect || fromRect;
  if (!toRect || toRect.width <= 0 || toRect.height <= 0) return null;

  let dx;
  let dy;
  let scale = 1;
  let restoreOrigin = false;

  if (scaleMode === "text") {
    dx = Math.round(refFrom.left - toRect.left);
    dy = Math.round((refFrom.top + refFrom.height / 2) - (toRect.top + toRect.height / 2));
  } else if (scaleMode === "lyric-slot") {
    dx = refFrom.left - toRect.left;
    dy = (refFrom.top + refFrom.height * 0.44) - (toRect.top + toRect.height * 0.44);
  } else if (scaleMode === "uniform") {
    dx = (refFrom.left + refFrom.width / 2) - (toRect.left + toRect.width / 2);
    dy = (refFrom.top + refFrom.height / 2) - (toRect.top + toRect.height / 2);
    scale = scaleOverride !== null
      ? scaleOverride
      : Math.max(0.62, Math.min(1.5, refFrom.height / Math.max(1, toRect.height)));
  } else {
    dx = (refFrom.left + refFrom.width / 2) - (toRect.left + toRect.width / 2);
    dy = (refFrom.top + refFrom.height / 2) - (toRect.top + toRect.height / 2);
    if (scaleOverride !== null) scale = scaleOverride;
  }

  const fromTransform =
    Math.abs(scale - 1) > 0.01
      ? `translate3d(${dx.toFixed(1)}px, ${dy.toFixed(1)}px, 0) scale(${scale.toFixed(4)})`
      : `translate3d(${dx.toFixed(1)}px, ${dy.toFixed(1)}px, 0)`;

  const kfFrom = { transform: fromTransform };
  const kfTo = { transform: "translate3d(0, 0, 0) scale(1)" };
  if (opacityFrom !== null) {
    kfFrom.opacity = opacityFrom;
    kfTo.opacity = 1;
  }

  const anim = node.animate([kfFrom, kfTo], {
    duration: nyxDur(duration),
    delay: nyxDur(delay),
    easing,
    fill: "backwards",
  });
  if (restoreOrigin) {
    const cleanup = () => {
      node.style.transformOrigin = "";
    };
    anim.onfinish = cleanup;
    anim.oncancel = cleanup;
  }
  return anim;
}

function getCinemaMorphRefs() {
  return {
    sidebar: document.querySelector(".sidebar"),
    titlebar: document.querySelector(".titlebar"),
    pageFrame: document.querySelector(".page-frame"),
    immTopbar: el.immersive ? el.immersive.querySelector(".immersive-topbar") : null,
    immLeft: el.immersive ? el.immersive.querySelector(".imm-left") : null,
    immCover: document.querySelector(".imm-cover-wrap"),
    immActions: document.getElementById("imm-actions"),
    dockCover: document.querySelector(".dock-cover-box"),
    playbarCapsule: document.querySelector(".playbar-capsule"),
    dockLeft: document.querySelector(".dock-left"),
    dockTransport: document.querySelector(".transport-row"),
    dockScrubber: document.querySelector(".scrubber-row"),
    volumeBox: document.querySelector(".vol-wrap"),
    btnImmAddPl: document.getElementById("btn-imm-add-pl"),
    btnImmMore: document.getElementById("btn-imm-more"),
    btnDockMore: document.getElementById("btn-dock-more"),
    btnLyrics: document.getElementById("btn-lyrics"),
    btnPlay: document.getElementById("btn-play"),
    btnPrev: document.getElementById("btn-prev"),
    btnNext: document.getElementById("btn-next"),
    cinemaBackdrop: el.cinemaOverlay ? el.cinemaOverlay.querySelector(".cinema-backdrop") : null,
    cinemaTopbar: el.cinemaOverlay ? el.cinemaOverlay.querySelector(".cinema-topbar") : null,
    cinemaCover: el.cinemaOverlay ? el.cinemaOverlay.querySelector(".cinema-cover-wrap") : null,
    cinemaDeck: el.cinemaOverlay ? el.cinemaOverlay.querySelector(".cinema-deck") : null,
    cinemaScrubber: el.cinemaOverlay ? el.cinemaOverlay.querySelector(".cinema-scrubber-block") : null,
    cinemaTransport: el.cinemaOverlay ? el.cinemaOverlay.querySelector(".cinema-transport") : null,
    cinemaVolumeRow: el.cinemaOverlay ? el.cinemaOverlay.querySelector(".cinema-volume-row") : null,
    cinemaVolMaxIco: el.cinemaOverlay ? el.cinemaOverlay.querySelector(".cinema-vol-max-ico") : null,
    cinemaPaneToggles: el.cinemaOverlay ? el.cinemaOverlay.querySelector(".cinema-pane-toggles") : null,
    btnCinemaAddPl: document.getElementById("btn-cinema-add-pl"),
    btnCinemaMore: document.getElementById("btn-cinema-more"),
    btnCinemaPlay: document.getElementById("btn-cinema-play"),
    btnCinemaPrev: document.getElementById("btn-cinema-prev"),
    btnCinemaNext: document.getElementById("btn-cinema-next"),
    btnCinemaDevice: document.getElementById("btn-cinema-device"),
    btnCinemaTabQueue: document.getElementById("btn-cinema-tab-queue"),
    btnCinemaTabLyrics: document.getElementById("btn-cinema-tab-lyrics"),
  };
}

function resetCinemaTransitionState() {
  if (cinemaMorphTimer) {
    clearTimeout(cinemaMorphTimer);
    cinemaMorphTimer = 0;
  }
  resetCinemaRightCollapseState();
  const r = getCinemaMorphRefs();
  cancelAllArtworkFlyers();
  document.body.classList.remove("cinema-morphing", "cinema-capsule-hidden", "cinema-hide-dock-sources", "cinema-hide-imm-sources");
  if (el.cinemaOverlay) {
    el.cinemaOverlay.classList.remove("morphing", "closing");
  }
  [
    r.cinemaCover,
    r.dockCover,
    r.immCover,
    r.immLeft,
    el.immTitle,
    el.immArtist,
    r.dockTransport,
    r.dockScrubber,
    r.volumeBox,
    el.btnDockLove,
    r.btnDockMore,
    r.btnLyrics,
    el.cinemaTitle,
    el.cinemaArtist,
    el.btnCinemaLove,
    r.btnCinemaMore,
    r.cinemaScrubber,
    r.cinemaTransport,
    r.cinemaVolumeRow,
    r.btnCinemaTabLyrics,
  ].forEach((node) => {
    if (node) node.style.visibility = "";
  });
  [
    el.cinemaOverlay,
    r.cinemaBackdrop,
    r.cinemaTopbar,
    r.cinemaDeck,
    el.cinemaRightSlot,
    immRightEl,
    r.sidebar,
    r.titlebar,
    r.pageFrame,
    r.immTopbar,
    r.immLeft,
    r.immActions,
    r.playbarCapsule,
    r.dockLeft,
    r.dockScrubber,
    r.volumeBox,
    el.immTitle,
    el.immArtist,
    el.immAlbum,
    r.btnImmAddPl,
    r.btnImmMore,
    el.btnDockLove,
    r.btnDockMore,
    r.btnLyrics,
    el.btnShuffle,
    r.btnPrev,
    r.btnPlay,
    r.btnNext,
    el.btnRepeat,
    el.cinemaTitle,
    el.cinemaArtist,
    el.cinemaAlbum,
    r.btnCinemaAddPl,
    el.btnCinemaLove,
    r.btnCinemaMore,
    r.cinemaScrubber,
    r.cinemaTransport,
    el.btnCinemaShuffle,
    r.btnCinemaPrev,
    r.btnCinemaPlay,
    r.btnCinemaNext,
    el.btnCinemaRepeat,
    r.cinemaVolumeRow,
    r.cinemaVolMaxIco,
    r.cinemaPaneToggles,
    r.btnCinemaDevice,
    r.btnCinemaTabQueue,
    r.btnCinemaTabLyrics,
  ].forEach((node) => {
    if (!node) return;
    node.getAnimations().forEach((a) => a.cancel());
    node.style.transformOrigin = "";
  });
}

function toggleCinema(forceState, instant = false) {
  if (!el.cinemaOverlay) return;
  const next = typeof forceState === "boolean" ? forceState : !cinemaOpen;
  const overlayHasOpen = el.cinemaOverlay.classList.contains("open");
  const overlayMorphing = el.cinemaOverlay.classList.contains("morphing") || el.cinemaOverlay.classList.contains("closing");
  if (next === cinemaOpen && next === overlayHasOpen && !overlayMorphing) return;
  const tok = ++cinemaAnimToken;
  cinemaOpen = next;

  const r = getCinemaMorphRefs();
  closeAudioDeviceMenu(true);
  resetCinemaTransitionState();

  if (next) {
    lastCinemaTrigger = document.activeElement;
    el.cinemaOverlay.classList.remove("open");
    cinemaOpenedFromImmersive = Boolean(immersiveOpen);
    refreshCinemaAudioDevice();
    const srcCover = cinemaOpenedFromImmersive && r.immCover ? r.immCover : r.dockCover;
    const snap = {
      coverRect: srcCover ? srcCover.getBoundingClientRect() : null,
      coverRadius: srcCover ? getComputedStyle(srcCover).borderRadius : "16px",
      coverShadow: srcCover ? getComputedStyle(srcCover).boxShadow : "none",
      titleRect: getTextVisualRect(cinemaOpenedFromImmersive ? el.immTitle : el.dockTitle),
      titleFs: parseFloat(getComputedStyle(cinemaOpenedFromImmersive ? el.immTitle : el.dockTitle).fontSize) || 20,
      artistRect: getTextVisualRect(cinemaOpenedFromImmersive ? el.immArtist : el.dockArtist),
      artistFs: parseFloat(getComputedStyle(cinemaOpenedFromImmersive ? el.immArtist : el.dockArtist).fontSize) || 14,
      loveRect: el.btnDockLove ? el.btnDockLove.getBoundingClientRect() : null,
      moreRect: (r.btnDockMore || r.btnImmMore)?.getBoundingClientRect() || null,
      sliderRect: el.progressSlider ? el.progressSlider.getBoundingClientRect() : null,
      shuffleRect: el.btnShuffle ? el.btnShuffle.getBoundingClientRect() : null,
      prevRect: r.btnPrev ? r.btnPrev.getBoundingClientRect() : null,
      playRect: r.btnPlay ? r.btnPlay.getBoundingClientRect() : null,
      nextRect: r.btnNext ? r.btnNext.getBoundingClientRect() : null,
      repeatRect: el.btnRepeat ? el.btnRepeat.getBoundingClientRect() : null,
      volRect: r.volumeBox ? r.volumeBox.getBoundingClientRect() : null,
      lyricsBtnRect: r.btnLyrics ? r.btnLyrics.getBoundingClientRect() : null,
      immRightRect: cinemaOpenedFromImmersive && immRightEl ? immRightEl.getBoundingClientRect() : null,
    };

    if (immRightEl && el.cinemaRightSlot && immRightEl.parentElement !== el.cinemaRightSlot) {
      el.cinemaRightSlot.appendChild(immRightEl);
    }

    cinemaRightCollapsed = false;
    el.cinemaOverlay.classList.remove("right-collapsed", "right-collapsing", "closing");

    // Add cinema-morphing BEFORE cinema-open so .app-shell NEVER flashes to opacity:0 during layout measurement!
    if (!instant) {
      document.body.classList.add("cinema-morphing", "cinema-capsule-hidden");
    }
    el.cinemaOverlay.classList.add("open", "morphing");
    document.body.classList.add("cinema-open");
    syncOverlayInert();
    void el.cinemaOverlay.offsetHeight;
    try { el.cinemaOverlay.focus({ preventScroll: true }); } catch (_) {}

    lastRenderedCurText = "";
    lastRenderedTotText = "";
    lastRenderedSliderVal = "";
    renderPlaybackFrame();
    syncDockLoveUi(false);
    syncCinemaPaneButtons();
    updateLyricScrollTarget(true);
    if (typeof ensureTickLoop === "function") ensureTickLoop();

    if (instant) {
      el.cinemaOverlay.classList.remove("morphing", "closing");
      return;
    }

    const openDur = 500;
    cinemaMorphTimer = setTimeout(() => {
      cinemaMorphTimer = 0;
      if (tok !== cinemaAnimToken) return;
      document.body.classList.remove("cinema-morphing", "cinema-capsule-hidden", "cinema-hide-dock-sources", "cinema-hide-imm-sources");
      el.cinemaOverlay.classList.remove("morphing", "closing");
      [
        r.sidebar,
        r.titlebar,
        r.immTopbar,
        r.pageFrame,
        el.immAlbum,
        r.immActions,
        r.dockLeft,
        r.cinemaBackdrop,
        r.cinemaTopbar,
        r.btnCinemaAddPl,
        el.cinemaTitle,
        el.cinemaArtist,
        el.cinemaAlbum,
        el.btnCinemaLove,
        r.btnCinemaMore,
        r.cinemaScrubber,
        r.cinemaVolumeRow,
        r.cinemaVolMaxIco,
        r.btnCinemaDevice,
        r.btnCinemaTabQueue,
        r.btnCinemaTabLyrics,
        el.btnCinemaShuffle,
        r.btnCinemaPrev,
        r.btnCinemaPlay,
        r.btnCinemaNext,
        el.btnCinemaRepeat,
        immRightEl,
      ].forEach((node) => {
        if (node) node.getAnimations().forEach((a) => a.cancel());
      });
      void el.cinemaOverlay.offsetHeight;
    }, nyxDur(openDur + 40));

    // Hide ONLY the shared source nodes via pure CSS opacity (never inline visibility:hidden which triggers Blink's stale visibility cache with WAAPI!)
    document.body.classList.add("cinema-hide-dock-sources");
    if (cinemaOpenedFromImmersive) {
      document.body.classList.add("cinema-hide-imm-sources");
    }

    // Smoothly fade OUT non-shared Immersive / Dock elements (sidebar & titlebar transition via pure CSS!)
    [el.immAlbum, r.immActions, r.dockLeft].forEach((node) => {
      if (!node) return;
      node.animate([{ opacity: 1 }, { opacity: 0 }], {
        duration: nyxDur(210),
        easing: "ease-out",
        fill: "forwards",
      });
    });
    if (r.immTopbar) {
      r.immTopbar.animate(
        [
          { transform: "translate3d(0, 0, 0)", opacity: 1 },
          { transform: "translate3d(0, -10px, 0)", opacity: 0 },
        ],
        { duration: nyxDur(250), easing: "ease-out", fill: "forwards" }
      );
    }
    if (r.pageFrame) {
      r.pageFrame.animate([{ opacity: 1 }, { opacity: 0 }], {
        duration: nyxDur(300),
        easing: "ease-out",
        fill: "forwards",
      });
    }

    // Soft cross-fade of Cinema backdrop tint
    if (r.cinemaBackdrop) {
      r.cinemaBackdrop.animate([{ opacity: 0.001 }, { opacity: 1 }], {
        duration: nyxDur(380),
        easing: "ease-out",
        fill: "backwards",
      });
    }

    // 1. 1:1 High-Res Shared Album Artwork Flight (unified fluid curve!)
    if (snap.coverRect && snap.coverRect.width > 0 && r.cinemaCover && currentArt) {
      nyxFlyArtwork(snap.coverRect, snap.coverRadius, r.cinemaCover, currentArt, openDur, NYX_CINEMA_EASE, snap.coverShadow);
    }

    // 2. Live Lyrics / Queue Column Fluid Glide
    if (snap.immRightRect && snap.immRightRect.width > 0 && immRightEl) {
      flipElementFromRect(immRightEl, snap.immRightRect, {
        duration: openDur,
        easing: NYX_CINEMA_EASE,
        scaleMode: "lyric-slot",
      });
    }

    // 3. Shared Title & Artist Morph
    const cinTitleFs = el.cinemaTitle ? parseFloat(getComputedStyle(el.cinemaTitle).fontSize) || 17 : 17;
    const cinArtistFs = el.cinemaArtist ? parseFloat(getComputedStyle(el.cinemaArtist).fontSize) || 13.5 : 13.5;
    flipElementFromRect(el.cinemaTitle, snap.titleRect, {
      duration: openDur,
      easing: NYX_CINEMA_EASE,
      scaleMode: "text",
      fromFontSize: snap.titleFs,
      toFontSize: cinTitleFs,
      useVisualText: true,
    });
    flipElementFromRect(el.cinemaArtist, snap.artistRect, {
      duration: openDur,
      easing: NYX_CINEMA_EASE,
      scaleMode: "text",
      fromFontSize: snap.artistFs,
      toFontSize: cinArtistFs,
      useVisualText: true,
    });

    // 4. Shared Action Icons (♡ & ... glide side-by-side from dock)
    flipElementFromRect(el.btnCinemaLove, snap.loveRect, { duration: openDur, easing: NYX_CINEMA_EASE, scaleMode: "uniform" });
    flipElementFromRect(r.btnCinemaMore, snap.moreRect, { duration: openDur, easing: NYX_CINEMA_EASE, scaleMode: "uniform" });

    // 5. Shared Progress Scrubber & 5 Transport Buttons (silky fluid curve, pure transform FLIP)
    flipElementFromRect(r.cinemaScrubber, snap.sliderRect, {
      duration: 480,
      delay: 0,
      easing: NYX_CINEMA_EASE,
      scaleMode: "center",
      anchorNode: el.cinemaProgressSlider,
      fromAnchorRect: snap.sliderRect,
    });
    flipElementFromRect(el.btnCinemaShuffle, snap.shuffleRect, { duration: openDur, delay: 18, easing: NYX_CINEMA_EASE, scaleMode: "uniform" });
    flipElementFromRect(r.btnCinemaPrev, snap.prevRect, { duration: openDur, delay: 18, easing: NYX_CINEMA_EASE, scaleMode: "uniform" });
    flipElementFromRect(r.btnCinemaPlay, snap.playRect, { duration: openDur, delay: 18, easing: NYX_CINEMA_EASE, scaleMode: "uniform" });
    flipElementFromRect(r.btnCinemaNext, snap.nextRect, { duration: openDur, delay: 18, easing: NYX_CINEMA_EASE, scaleMode: "uniform" });
    flipElementFromRect(el.btnCinemaRepeat, snap.repeatRect, { duration: openDur, delay: 18, easing: NYX_CINEMA_EASE, scaleMode: "uniform" });

    // 6. Shared Volume Row & Lyrics Toggle
    flipElementFromRect(r.cinemaVolumeRow, snap.volRect, {
      duration: 490,
      delay: 0,
      easing: NYX_CINEMA_EASE,
      scaleMode: "uniform",
      scaleOverride: 0.88,
    });
    flipElementFromRect(r.btnCinemaTabLyrics, snap.lyricsBtnRect, {
      duration: openDur,
      delay: 24,
      easing: NYX_CINEMA_EASE,
      scaleMode: "uniform",
    });

    // 7. Cinema-ONLY elements gently FADE IN (never nest WAAPI inside cinemaScrubber/cinemaVolumeRow!)
    [
      { node: r.btnCinemaAddPl, dur: 260 },
      { node: r.btnCinemaDevice, dur: 280 },
      { node: r.btnCinemaTabQueue, dur: 260 },
    ].forEach(({ node, dur }) => {
      if (!node) return;
      node.animate([{ opacity: 0.001 }, { opacity: 1 }], {
        duration: nyxDur(dur),
        easing: "ease-out",
      });
    });
  } else {
    const finishInstantClose = () => {
      if (tok !== cinemaAnimToken) return;
      if (immRightEl && immBodyEl && immRightEl.parentElement !== immBodyEl) {
        immBodyEl.appendChild(immRightEl);
      }
      el.cinemaOverlay.classList.remove("open", "morphing", "closing");
      document.body.classList.remove("cinema-open", "cinema-morphing", "cinema-capsule-hidden", "cinema-hide-dock-sources", "cinema-hide-imm-sources");
      syncOverlayInert();
      const restore = lastCinemaTrigger;
      lastCinemaTrigger = null;
      if (restore && document.contains(restore) && typeof restore.focus === "function") {
        try { restore.focus({ preventScroll: true }); } catch (_) {}
      }
      if (immersiveOpen) {
        updateLyricScrollTarget(true);
        refreshAllSegmentedPills(false);
      }
      if (typeof ensureTickLoop === "function") ensureTickLoop();
    };

    if (instant) {
      finishInstantClose();
      return;
    }

    // Capture exact Cinema element positions BEFORE closing
    const snap = {
      coverRect: r.cinemaCover ? r.cinemaCover.getBoundingClientRect() : null,
      coverRadius: r.cinemaCover ? getComputedStyle(r.cinemaCover).borderRadius : "16px",
      coverShadow: r.cinemaCover ? getComputedStyle(r.cinemaCover).boxShadow : "none",
      titleRect: getTextVisualRect(el.cinemaTitle),
      titleFs: el.cinemaTitle ? parseFloat(getComputedStyle(el.cinemaTitle).fontSize) || 17 : 17,
      artistRect: getTextVisualRect(el.cinemaArtist),
      artistFs: el.cinemaArtist ? parseFloat(getComputedStyle(el.cinemaArtist).fontSize) || 13.5 : 13.5,
      loveRect: el.btnCinemaLove ? el.btnCinemaLove.getBoundingClientRect() : null,
      moreRect: r.btnCinemaMore ? r.btnCinemaMore.getBoundingClientRect() : null,
      sliderRect: el.cinemaProgressSlider ? el.cinemaProgressSlider.getBoundingClientRect() : null,
      shuffleRect: el.btnCinemaShuffle ? el.btnCinemaShuffle.getBoundingClientRect() : null,
      prevRect: r.btnCinemaPrev ? r.btnCinemaPrev.getBoundingClientRect() : null,
      playRect: r.btnCinemaPlay ? r.btnCinemaPlay.getBoundingClientRect() : null,
      nextRect: r.btnCinemaNext ? r.btnCinemaNext.getBoundingClientRect() : null,
      repeatRect: el.btnCinemaRepeat ? el.btnCinemaRepeat.getBoundingClientRect() : null,
      volRect: r.cinemaVolumeRow ? r.cinemaVolumeRow.getBoundingClientRect() : null,
      lyricsBtnRect: r.btnCinemaTabLyrics ? r.btnCinemaTabLyrics.getBoundingClientRect() : null,
      immRightRect: !cinemaRightCollapsed && immRightEl ? immRightEl.getBoundingClientRect() : null,
    };

    const wasRightCollapsed = cinemaRightCollapsed;
    cinemaRightCollapsed = false;
    el.cinemaOverlay.classList.remove("right-collapsed", "right-collapsing");

    // Reparent live lyrics/queue back into Sidebar Immersive immediately
    if (immRightEl && immBodyEl && immRightEl.parentElement !== immBodyEl) {
      immBodyEl.appendChild(immRightEl);
    }

    // Keep #cinema-overlay open (non-interactive via .closing) ONLY to smoothly FADE OUT Cinema-only elements!
    el.cinemaOverlay.classList.add("morphing", "closing");
    document.body.classList.remove("cinema-open");
    document.body.classList.add("cinema-morphing", "cinema-capsule-hidden");
    syncOverlayInert();
    void el.cinemaOverlay.offsetHeight;

    const closeDur = 460;
    cinemaMorphTimer = setTimeout(() => {
      cinemaMorphTimer = 0;
      if (tok !== cinemaAnimToken) return;
      el.cinemaOverlay.classList.remove("open", "morphing", "closing");
      document.body.classList.remove("cinema-morphing", "cinema-capsule-hidden", "cinema-hide-dock-sources", "cinema-hide-imm-sources");
      syncOverlayInert();
      const restore = lastCinemaTrigger;
      lastCinemaTrigger = null;
      if (restore && document.contains(restore) && typeof restore.focus === "function") {
        try { restore.focus({ preventScroll: true }); } catch (_) {}
      }
      [
        r.cinemaBackdrop,
        r.cinemaTopbar,
        r.btnCinemaAddPl,
        r.btnCinemaDevice,
        r.btnCinemaTabQueue,
        r.sidebar,
        r.titlebar,
        r.immTopbar,
        el.immTitle,
        el.immArtist,
        el.immAlbum,
        r.immActions,
        r.dockLeft,
        r.dockScrubber,
        r.volumeBox,
        el.btnDockLove,
        r.btnDockMore,
        r.btnLyrics,
        el.btnShuffle,
        r.btnPrev,
        r.btnPlay,
        r.btnNext,
        el.btnRepeat,
        immRightEl,
      ].forEach((node) => {
        if (node) node.getAnimations().forEach((a) => a.cancel());
      });
      if (el.immersive) void el.immersive.offsetHeight;
    }, nyxDur(closeDur + 40));

    // Shared Cinema elements are hidden cleanly by CSS `.cinema-overlay.closing` (opacity: 0, no visibility:hidden!).
    [r.cinemaBackdrop, r.btnCinemaAddPl, r.btnCinemaDevice, r.btnCinemaTabQueue].forEach((node) => {
      if (!node) return;
      node.animate([{ opacity: 1 }, { opacity: 0 }], {
        duration: nyxDur(190),
        easing: "ease-out",
        fill: "forwards",
      });
    });

    // Smoothly fade IN the floating playbar glass capsule shell on next frame as controls dock into it
    requestAnimationFrame(() => {
      if (tok === cinemaAnimToken) {
        document.body.classList.remove("cinema-capsule-hidden");
      }
    });

    if (immersiveOpen) {
      updateLyricScrollTarget(true);
      refreshAllSegmentedPills(false);
    }
    if (typeof ensureTickLoop === "function") ensureTickLoop();

    const toImm = Boolean(cinemaOpenedFromImmersive && immersiveOpen);
    const targetCover = toImm && r.immCover ? r.immCover : r.dockCover;

    // 1. 1:1 Shared Artwork Flight back (unified fluid curve!)
    if (snap.coverRect && snap.coverRect.width > 0 && targetCover && currentArt) {
      nyxFlyArtwork(snap.coverRect, snap.coverRadius, targetCover, currentArt, closeDur, NYX_CINEMA_EASE, snap.coverShadow);
    }

    // 2. Live Lyrics / Queue Column glides seamlessly back into Sidebar Immersive (or fades in if collapsed)
    if (toImm && immRightEl) {
      if (!wasRightCollapsed && snap.immRightRect && snap.immRightRect.width > 0) {
        flipElementFromRect(immRightEl, snap.immRightRect, {
          duration: closeDur,
          easing: NYX_CINEMA_EASE,
          scaleMode: "lyric-slot",
        });
      } else {
        immRightEl.animate(
          [
            { opacity: 0.001, transform: "translate3d(24px, 0, 0)" },
            { opacity: 1, transform: "translate3d(0, 0, 0)" },
          ],
          { duration: nyxDur(340), delay: nyxDur(100), easing: NYX_CINEMA_EASE, fill: "backwards" }
        );
      }
    }

    // 3. Shared Title & Artist glide back to .imm-left; non-shared Album & Actions softly fade in
    if (toImm) {
      const immTitleFs = el.immTitle ? parseFloat(getComputedStyle(el.immTitle).fontSize) || 24 : 24;
      const immArtistFs = el.immArtist ? parseFloat(getComputedStyle(el.immArtist).fontSize) || 15.5 : 15.5;
      flipElementFromRect(el.immTitle, snap.titleRect, {
        duration: closeDur,
        easing: NYX_CINEMA_EASE,
        scaleMode: "text",
        fromFontSize: snap.titleFs,
        toFontSize: immTitleFs,
        useVisualText: true,
      });
      flipElementFromRect(el.immArtist, snap.artistRect, {
        duration: closeDur,
        easing: NYX_CINEMA_EASE,
        scaleMode: "text",
        fromFontSize: snap.artistFs,
        toFontSize: immArtistFs,
        useVisualText: true,
      });
      [el.immAlbum, r.immActions].forEach((node) => {
        if (!node) return;
        node.animate(
          [
            { opacity: 0.001, transform: "translate3d(0, 6px, 0)" },
            { opacity: 1, transform: "translate3d(0, 0, 0)" },
          ],
          { duration: nyxDur(280), delay: nyxDur(150), easing: "ease-out", fill: "backwards" }
        );
      });
    }

    // 4. Shared Dock Controls glide smoothly down from Cinema Deck into Floating Playbar Capsule
    flipElementFromRect(el.btnDockLove, snap.loveRect, { duration: closeDur, easing: NYX_CINEMA_EASE, scaleMode: "uniform" });
    flipElementFromRect(r.btnDockMore, snap.moreRect, { duration: closeDur, easing: NYX_CINEMA_EASE, scaleMode: "uniform" });
    flipElementFromRect(el.btnShuffle, snap.shuffleRect, { duration: 440, delay: 0, easing: NYX_CINEMA_EASE, scaleMode: "uniform" });
    flipElementFromRect(r.btnPrev, snap.prevRect, { duration: 440, delay: 0, easing: NYX_CINEMA_EASE, scaleMode: "uniform" });
    flipElementFromRect(r.btnPlay, snap.playRect, { duration: 440, delay: 0, easing: NYX_CINEMA_EASE, scaleMode: "uniform" });
    flipElementFromRect(r.btnNext, snap.nextRect, { duration: 440, delay: 0, easing: NYX_CINEMA_EASE, scaleMode: "uniform" });
    flipElementFromRect(el.btnRepeat, snap.repeatRect, { duration: 440, delay: 0, easing: NYX_CINEMA_EASE, scaleMode: "uniform" });
    flipElementFromRect(r.dockScrubber, snap.sliderRect, {
      duration: closeDur,
      delay: 18,
      easing: NYX_CINEMA_EASE,
      scaleMode: "center",
      anchorNode: el.progressSlider,
      fromAnchorRect: snap.sliderRect,
    });
    flipElementFromRect(r.volumeBox, snap.volRect, {
      duration: 440,
      delay: 0,
      easing: NYX_CINEMA_EASE,
      scaleMode: "uniform",
      scaleOverride: 1.1,
    });
    flipElementFromRect(r.btnLyrics, snap.lyricsBtnRect, {
      duration: closeDur,
      delay: 24,
      easing: NYX_CINEMA_EASE,
      scaleMode: "uniform",
    });

    // 5. Chrome & non-shared Dock elements gently fade/slide back in (sidebar & titlebar transition via pure CSS!)
    if (toImm && r.immTopbar) {
      r.immTopbar.animate(
        [
          { transform: "translate3d(0, -10px, 0)", opacity: 0.001 },
          { transform: "translate3d(0, 0, 0)", opacity: 1 },
        ],
        { duration: nyxDur(300), easing: "ease-out" }
      );
    }
    if (r.dockLeft) {
      r.dockLeft.animate([{ opacity: 0.001 }, { opacity: 1 }], {
        duration: nyxDur(260),
        easing: "ease-out",
      });
    }
  }
}

function readLocalJson(key, fallback = null) {
  try {
    const raw = localStorage.getItem(key);
    return raw ? JSON.parse(raw) : fallback;
  } catch {
    return fallback;
  }
}

function writeLocalJson(key, value) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch (_) {}
}

let cachedProfile = readLocalJson("nyx_cache_profile", { name: "", avatar: "" }) || { name: "", avatar: "" };
let lastUserPillSig = "";

function renderUserPill() {
  const customName = (settings.displayName || "").trim();
  const detectedName = (engineState.userName || cachedProfile.name || "").trim();
  const displayName = customName || detectedName || (engineState.authorized ? "Apple Music" : t("user.notSignedIn"));

  const customAvatar = (settings.avatarUrl || "").trim();
  const detectedAvatar = (engineState.userAvatar || cachedProfile.avatar || "").trim();
  const avatarSrc = customAvatar || detectedAvatar;

  const sig = `${displayName}|${avatarSrc}|${customName ? 1 : 0}|${detectedName ? 1 : 0}|${lastAppliedLang}`;
  if (sig === lastUserPillSig) return;
  lastUserPillSig = sig;

  el.userPillName.textContent = displayName;
  if (avatarSrc) {
    el.userPillImg.src = avatarSrc;
    el.userPillImg.classList.remove("hidden");
    el.userPillAvatar.classList.add("hidden");
  } else {
    el.userPillImg.classList.add("hidden");
    el.userPillAvatar.classList.remove("hidden");
    if (customName || detectedName) {
      el.userPillAvatar.textContent = displayName.slice(0, 1).toUpperCase();
    }
  }
}

document.getElementById("dock-track-trigger").addEventListener("click", () => toggleImmersive());
if (el.dockArtist) {
  el.dockArtist.addEventListener("click", (e) => {
    const np = engineState.nowPlaying;
    if (!np || !np.artist) return;
    e.stopPropagation();
    openArtist({
      artistName: np.artist,
      songCatalogId: np.catalogId || "",
      songId: np.id || "",
    });
  });
}
if (el.immArtist) {
  el.immArtist.addEventListener("click", (e) => {
    const np = engineState.nowPlaying;
    if (!np || !np.artist) return;
    e.stopPropagation();
    openArtist({
      artistName: np.artist,
      songCatalogId: np.catalogId || "",
      songId: np.id || "",
    });
  });
}
const lovedTrackMap = new Map();

function getLoveTrackKey(item) {
  if (!item) return "";
  return String(item.catalogId || item.id || "").trim();
}

function syncDockLoveUi(pop = false) {
  const np = engineState.nowPlaying;
  const key = getLoveTrackKey(np);
  const isLoved = Boolean(key && lovedTrackMap.get(key));
  const titleStr = isLoved ? t("dock.unloveTitle") : t("dock.loveTitle");
  for (const btn of [el.btnDockLove, el.btnCinemaLove]) {
    if (!btn) continue;
    btn.classList.toggle("loved", isLoved);
    btn.title = titleStr;
    btn.setAttribute("aria-label", titleStr);
    btn.setAttribute("aria-pressed", String(isLoved));
    if (pop) {
      btn.classList.remove("heart-pop");
      void btn.offsetWidth;
      btn.classList.add("heart-pop");
    }
  }
}

function setTrackLovedState(item, loved, pop = false) {
  const key = getLoveTrackKey(item);
  if (!key) return;
  lovedTrackMap.set(key, Boolean(loved));
  const curKey = getLoveTrackKey(engineState.nowPlaying);
  if (curKey && curKey === key) {
    syncDockLoveUi(pop);
  }
}

async function fetchSongRating(np) {
  const key = getLoveTrackKey(np);
  if (!key || !engineState.authorized) {
    syncDockLoveUi(false);
    return;
  }
  if (lovedTrackMap.has(key)) {
    syncDockLoveUi(false);
    return;
  }
  try {
    const res = await rpc("getSongRating", { id: np.id || "", catalogId: np.catalogId || "" });
    lovedTrackMap.set(key, Boolean(res && res.loved));
    if (getLoveTrackKey(engineState.nowPlaying) === key) {
      syncDockLoveUi(false);
    }
  } catch (_) {}
}

async function toggleCurrentSongLove(e) {
  if (e) e.stopPropagation();
  const np = engineState.nowPlaying;
  if (!np || (!np.id && !np.catalogId)) {
    showToast(t("toast.noCurrentSong"));
    return;
  }
  if (!engineState.authorized) {
    showToast(t("toast.signInRequired"), true);
    return;
  }
  const key = getLoveTrackKey(np);
  const nextLoved = !Boolean(lovedTrackMap.get(key));
  setTrackLovedState(np, nextLoved, true);
  try {
    await rpc(nextLoved ? "loveSong" : "unloveSong", {
      id: np.id || "",
      catalogId: np.catalogId || "",
    });
    showToast(
      t(nextLoved ? "toast.loved" : "toast.unloved", {
        title: np.title || t("common.songFallback"),
      })
    );
  } catch (err) {
    setTrackLovedState(np, !nextLoved, false);
    showToast((err && err.message) || t("toast.actionFailed"), true);
  }
}

if (el.btnDockLove) {
  el.btnDockLove.addEventListener("click", toggleCurrentSongLove);
}
if (el.btnCinemaLove) {
  el.btnCinemaLove.addEventListener("click", toggleCurrentSongLove);
}

document.getElementById("btn-dock-more").addEventListener("click", (e) => {
  e.stopPropagation();
  if (!engineState.nowPlaying) {
    showToast(t("toast.noCurrentSong"));
    return;
  }
  const rect = e.currentTarget.getBoundingClientRect();
  openItemActionMenu(engineState.nowPlaying, rect.right - 196, rect.top - 260, false, rect.left + rect.width / 2, rect.top);
});
document.getElementById("btn-imm-add-pl").addEventListener("click", () => {
  if (engineState.nowPlaying) openPlaylistModal(engineState.nowPlaying);
});
document.getElementById("btn-imm-more").addEventListener("click", (e) => {
  e.stopPropagation();
  if (!engineState.nowPlaying) return;
  const rect = e.currentTarget.getBoundingClientRect();
  openItemActionMenu(engineState.nowPlaying, rect.left, rect.bottom + 8, false, rect.left + rect.width / 2, rect.bottom);
});
document.getElementById("btn-lyrics").addEventListener("click", () => toggleImmersive());
document.getElementById("btn-close-immersive").addEventListener("click", () => toggleImmersive(false));

// Full-Window Cinema Triggers & Controls
const btnImmCinemaEl = document.getElementById("btn-imm-cinema");
const btnCinemaHandleEl = document.getElementById("btn-cinema-handle");
const btnCinemaExitEl = document.getElementById("btn-cinema-exit");
const btnCinemaMinEl = document.getElementById("cinema-min");
const btnCinemaMaxEl = document.getElementById("cinema-max");
const btnCinemaWinCloseEl = document.getElementById("cinema-win-close");
const btnCinemaAddPlEl = document.getElementById("btn-cinema-add-pl");
const btnCinemaMoreEl = document.getElementById("btn-cinema-more");
const btnCinemaDeviceEl = document.getElementById("btn-cinema-device");

if (btnImmCinemaEl) btnImmCinemaEl.addEventListener("click", () => toggleCinema(true));
if (btnCinemaHandleEl) btnCinemaHandleEl.addEventListener("click", () => toggleCinema(false));
if (btnCinemaExitEl) btnCinemaExitEl.addEventListener("click", () => toggleCinema(false));
if (btnCinemaMinEl) btnCinemaMinEl.addEventListener("click", () => appWindow.minimize());
if (btnCinemaMaxEl) btnCinemaMaxEl.addEventListener("click", () => appWindow.toggleMaximize());
if (btnCinemaWinCloseEl) btnCinemaWinCloseEl.addEventListener("click", () => appWindow.close());
if (btnCinemaDeviceEl) {
  btnCinemaDeviceEl.addEventListener("click", (e) => {
    e.stopPropagation();
    openAudioDeviceMenu(btnCinemaDeviceEl);
  });
}
if (btnCinemaAddPlEl) {
  btnCinemaAddPlEl.addEventListener("click", () => {
    if (engineState.nowPlaying) openPlaylistModal(engineState.nowPlaying);
  });
}
if (btnCinemaMoreEl) {
  btnCinemaMoreEl.addEventListener("click", (e) => {
    e.stopPropagation();
    if (!engineState.nowPlaying) {
      showToast(t("toast.noCurrentSong"));
      return;
    }
    const rect = e.currentTarget.getBoundingClientRect();
    openItemActionMenu(engineState.nowPlaying, rect.right - 196, rect.bottom + 8, false, rect.left + rect.width / 2, rect.bottom);
  });
}
if (el.cinemaArtist) {
  el.cinemaArtist.addEventListener("click", (e) => {
    const np = engineState.nowPlaying;
    if (!np || !np.artist) return;
    e.stopPropagation();
    toggleCinema(false, true);
    openArtist({
      artistName: np.artist,
      songCatalogId: np.catalogId || "",
      songId: np.id || "",
    });
  });
}

const immTabsList = Array.from(document.querySelectorAll(".imm-tab"));
const cinemaPaneBtns = Array.from(document.querySelectorAll(".cinema-pane-btn[data-cinema-tab]"));
const immTabsPill = attachSegmentedPill(document.querySelector(".immersive-tabs"), ".imm-tab");
document.querySelectorAll(".theme-choices").forEach((group) => attachSegmentedPill(group, ".theme-choice"));

function getActiveImmPaneKey() {
  const activeTab = immTabsList.find((t) => t.classList.contains("active"));
  return activeTab ? activeTab.dataset.imm : "lyrics";
}

function syncCinemaPaneButtons() {
  const activeKey = getActiveImmPaneKey();
  cinemaPaneBtns.forEach((btn) => {
    const isAct = !cinemaRightCollapsed && btn.dataset.cinemaTab === activeKey;
    btn.classList.toggle("active", isAct);
    btn.setAttribute("aria-pressed", String(isAct));
  });
}

function switchImmersivePane(targetKey, animate = true) {
  const prevIdx = immTabsList.findIndex((t) => t.classList.contains("active"));
  const nextIdx = immTabsList.findIndex((t) => t.dataset.imm === targetKey);
  if (nextIdx < 0 || prevIdx === nextIdx) {
    syncCinemaPaneButtons();
    return;
  }
  const dir = nextIdx > prevIdx ? 1 : -1;
  immTabsList.forEach((t, idx) => {
    const isAct = idx === nextIdx;
    t.classList.toggle("active", isAct);
    t.setAttribute("aria-selected", String(isAct));
  });
  if (immTabsPill) immTabsPill.sync(animate);
  syncCinemaPaneButtons();
  document.querySelectorAll(".imm-pane").forEach((p) => p.classList.remove("active"));
  const nextPane = document.getElementById(`imm-pane-${targetKey}`);
  if (nextPane) {
    nextPane.classList.add("active");
    if (animate) {
      nextPane.animate(
        [
          { opacity: 0.25, transform: `translate3d(${dir * 18}px, 0, 0)` },
          { opacity: 1, transform: "translate3d(0, 0, 0)" },
        ],
        { duration: nyxDur(280), easing: NYX_SPRING }
      );
    }
    if (targetKey === "lyrics") {
      updateLyricScrollTarget(true);
    }
  }
}

immTabsList.forEach((tab) => {
  tab.addEventListener("click", () => switchImmersivePane(tab.dataset.imm, true));
});
cinemaPaneBtns.forEach((btn) => {
  btn.addEventListener("click", () => {
    const targetKey = btn.dataset.cinemaTab;
    if (!cinemaRightCollapsed && getActiveImmPaneKey() === targetKey) {
      setCinemaRightCollapsed(true, true);
    } else if (cinemaRightCollapsed) {
      switchImmersivePane(targetKey, false);
      setCinemaRightCollapsed(false, true);
    } else {
      switchImmersivePane(targetKey, true);
    }
  });
});

// Library Albums Grid <-> List FLIP Layout Switcher
const libAlbumsSegEl = document.getElementById("lib-albums-view-seg");
const libAlbumsSegPill = attachSegmentedPill(libAlbumsSegEl, ".nyx-seg-btn");
let libAlbumsLayout = "grid";
try {
  if (localStorage.getItem("nyx_lib_albums_layout") === "list") libAlbumsLayout = "list";
} catch (_) {}

function applyLibAlbumsLayout(mode, animateFlip = false) {
  const nextMode = mode === "list" ? "list" : "grid";
  libAlbumsLayout = nextMode;
  try {
    localStorage.setItem("nyx_lib_albums_layout", nextMode);
  } catch (_) {}

  if (libAlbumsSegEl) {
    libAlbumsSegEl.querySelectorAll(".nyx-seg-btn").forEach((b) => {
      const isAct = b.dataset.layout === nextMode;
      b.classList.toggle("active", isAct);
      b.setAttribute("aria-pressed", String(isAct));
    });
    if (libAlbumsSegPill) libAlbumsSegPill.sync(animateFlip);
  }
  if (!el.libAlbumsGrid) return;

  const cards = Array.from(el.libAlbumsGrid.querySelectorAll(".media-card"));
  const snaps = animateFlip
    ? cards
        .map((card) => {
          const cFirst = card.getBoundingClientRect();
          if (cFirst.bottom < -120 || cFirst.top > window.innerHeight + 120) return null;
          const art = card.querySelector(".card-art-wrap");
          const meta = card.querySelector(".card-meta-wrap");
          return {
            card,
            art,
            meta,
            cFirst,
            aFirst: art ? art.getBoundingClientRect() : null,
            mFirst: meta ? meta.getBoundingClientRect() : null,
          };
        })
        .filter(Boolean)
    : [];

  el.libAlbumsGrid.classList.toggle("is-list-mode", nextMode === "list");

  if (!snaps.length) return;
  const totalDur = nyxDur(420);
  snaps.forEach(({ card, art, meta, cFirst, aFirst, mFirst }, idx) => {
    card.getAnimations().forEach((a) => a.cancel());
    if (art) art.getAnimations().forEach((a) => a.cancel());
    if (meta) meta.getAnimations().forEach((a) => a.cancel());

    const cLast = card.getBoundingClientRect();
    const delay = nyxDur(Math.min(idx, 10) * 14);
    const cdx = cFirst.left - cLast.left;
    const cdy = cFirst.top - cLast.top;
    card.animate(
      [{ transform: `translate3d(${cdx}px, ${cdy}px, 0)` }, { transform: "translate3d(0, 0, 0)" }],
      { duration: totalDur, delay, easing: NYX_SPRING, fill: "backwards" }
    );
    if (art && aFirst) {
      const aLast = art.getBoundingClientRect();
      const adx = aFirst.left - aLast.left - cdx;
      const ady = aFirst.top - aLast.top - cdy;
      const scale = aFirst.width / Math.max(1, aLast.width);
      art.style.transformOrigin = "top left";
      const artAnim = art.animate(
        [
          { transform: `translate3d(${adx}px, ${ady}px, 0) scale(${scale})` },
          { transform: "translate3d(0, 0, 0) scale(1)" },
        ],
        { duration: totalDur, delay, easing: NYX_SPRING, fill: "backwards" }
      );
      const resetArtOrigin = () => {
        art.style.transformOrigin = "";
      };
      artAnim.onfinish = resetArtOrigin;
      artAnim.oncancel = resetArtOrigin;
    }
    if (meta && mFirst) {
      const mLast = meta.getBoundingClientRect();
      const mdx = mFirst.left - mLast.left - cdx;
      const mdy = mFirst.top - mLast.top - cdy;
      meta.animate(
        [{ transform: `translate3d(${mdx}px, ${mdy}px, 0)` }, { transform: "translate3d(0, 0, 0)" }],
        { duration: totalDur, delay, easing: NYX_SPRING, fill: "backwards" }
      );
    }
  });
}

if (libAlbumsSegEl) {
  libAlbumsSegEl.querySelectorAll(".nyx-seg-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (btn.dataset.layout === libAlbumsLayout) return;
      applyLibAlbumsLayout(btn.dataset.layout, true);
    });
  });
  applyLibAlbumsLayout(libAlbumsLayout, false);
}

// Transport Controls (Full + Mini + Cinema)
document.getElementById("btn-play").addEventListener("click", () => rpc("togglePlay").catch(console.error));
document.getElementById("btn-prev").addEventListener("click", () => rpc("previous").catch(console.error));
document.getElementById("btn-next").addEventListener("click", () => rpc("next").catch(console.error));
document.getElementById("btn-mini-play").addEventListener("click", () => rpc("togglePlay").catch(console.error));
document.getElementById("btn-mini-prev").addEventListener("click", () => rpc("previous").catch(console.error));
document.getElementById("btn-mini-next").addEventListener("click", () => rpc("next").catch(console.error));
el.btnShuffle.addEventListener("click", () => rpc("toggleShuffle").catch(console.error));
el.btnRepeat.addEventListener("click", () => rpc("cycleRepeat").catch(console.error));

const btnCinemaPlayEl = document.getElementById("btn-cinema-play");
const btnCinemaPrevEl = document.getElementById("btn-cinema-prev");
const btnCinemaNextEl = document.getElementById("btn-cinema-next");
if (btnCinemaPlayEl) btnCinemaPlayEl.addEventListener("click", () => rpc("togglePlay").catch(console.error));
if (btnCinemaPrevEl) btnCinemaPrevEl.addEventListener("click", () => rpc("previous").catch(console.error));
if (btnCinemaNextEl) btnCinemaNextEl.addEventListener("click", () => rpc("next").catch(console.error));
if (el.btnCinemaShuffle) el.btnCinemaShuffle.addEventListener("click", () => rpc("toggleShuffle").catch(console.error));
if (el.btnCinemaRepeat) el.btnCinemaRepeat.addEventListener("click", () => rpc("cycleRepeat").catch(console.error));

function setSliderFill(input, pctOverride = null) {
  if (!input) return;
  let pct = pctOverride;
  if (pct === null) {
    const min = Number(input.min || 0);
    const max = Number(input.max || 100);
    const val = Number(input.value || 0);
    pct = max > min ? ((val - min) / (max - min)) * 100 : 0;
  }
  const clamped = Math.max(0, Math.min(100, Number(pct) || 0));
  input.style.setProperty("--fill", `${clamped.toFixed(2)}%`);
}

let showRemainingTime = true;
let lastNonZeroVolume = 100;

function updateVolumeUi(volPct) {
  const v = Math.max(0, Math.min(100, Math.round(Number(volPct) || 0)));
  if (v > 0) lastNonZeroVolume = v;
  if (el.volumeSlider && document.activeElement !== el.volumeSlider) {
    el.volumeSlider.value = String(v);
  }
  if (el.cinemaVolumeSlider && document.activeElement !== el.cinemaVolumeSlider) {
    el.cinemaVolumeSlider.value = String(v);
  }
  setSliderFill(el.volumeSlider, v);
  setSliderFill(el.cinemaVolumeSlider, v);
  if (el.volIcoOn && el.volIcoMute) {
    el.volIcoOn.classList.toggle("hidden", v === 0);
    el.volIcoMute.classList.toggle("hidden", v > 0);
  }
  if (el.cinemaVolOn && el.cinemaVolMute) {
    el.cinemaVolOn.classList.toggle("hidden", v === 0);
    el.cinemaVolMute.classList.toggle("hidden", v > 0);
  }
}

el.progressSlider.addEventListener("input", () => {
  isScrubbing = true;
  const ratio = Number(el.progressSlider.value) / 1000;
  setSliderFill(el.progressSlider, ratio * 100);
  if (el.cinemaProgressSlider) {
    el.cinemaProgressSlider.value = el.progressSlider.value;
    setSliderFill(el.cinemaProgressSlider, ratio * 100);
  }
  if (lastDurSec > 0) {
    const sec = ratio * lastDurSec;
    const curStr = formatTimeSec(sec);
    const totStr = showRemainingTime ? `-${formatTimeSec(Math.max(0, lastDurSec - sec))}` : formatTimeSec(lastDurSec);
    el.timeCur.textContent = curStr;
    el.timeTot.textContent = totStr;
    if (el.cinemaTimeCur) el.cinemaTimeCur.textContent = curStr;
    if (el.cinemaTimeTot) el.cinemaTimeTot.textContent = totStr;
  }
});

if (el.timeTot) {
  el.timeTot.addEventListener("click", () => {
    showRemainingTime = !showRemainingTime;
    lastRenderedTotText = "";
    renderPlaybackFrame();
  });
}

el.progressSlider.addEventListener("change", () => {
  isScrubbing = false;
  if (lastDurationValid()) {
    const targetSec = (Number(el.progressSlider.value) / 1000) * lastDurSec;
    lastPosSec = targetSec;
    lastSyncAt = performance.now();
    ignoreRemoteTimeUntil = lastSyncAt + 900;
    syncDiscordPresence(true);
    rpc("seek", { sec: targetSec }).catch(console.error);
  }
});

if (el.cinemaProgressSlider) {
  el.cinemaProgressSlider.addEventListener("input", () => {
    isScrubbing = true;
    const ratio = Number(el.cinemaProgressSlider.value) / 1000;
    setSliderFill(el.cinemaProgressSlider, ratio * 100);
    el.progressSlider.value = el.cinemaProgressSlider.value;
    setSliderFill(el.progressSlider, ratio * 100);
    if (lastDurSec > 0) {
      const sec = ratio * lastDurSec;
      const curStr = formatTimeSec(sec);
      const totStr = showRemainingTime ? `-${formatTimeSec(Math.max(0, lastDurSec - sec))}` : formatTimeSec(lastDurSec);
      el.timeCur.textContent = curStr;
      el.timeTot.textContent = totStr;
      if (el.cinemaTimeCur) el.cinemaTimeCur.textContent = curStr;
      if (el.cinemaTimeTot) el.cinemaTimeTot.textContent = totStr;
    }
  });
  el.cinemaProgressSlider.addEventListener("change", () => {
    isScrubbing = false;
    if (lastDurationValid()) {
      const targetSec = (Number(el.cinemaProgressSlider.value) / 1000) * lastDurSec;
      lastPosSec = targetSec;
      lastSyncAt = performance.now();
      ignoreRemoteTimeUntil = lastSyncAt + 900;
      syncDiscordPresence(true);
      rpc("seek", { sec: targetSec }).catch(console.error);
    }
  });
}
if (el.cinemaTimeTot) {
  el.cinemaTimeTot.addEventListener("click", () => {
    showRemainingTime = !showRemainingTime;
    lastRenderedTotText = "";
    renderPlaybackFrame();
  });
}

if (el.miniProgressSlider) {
  el.miniProgressSlider.addEventListener("input", () => {
    isScrubbing = true;
    const ratio = Number(el.miniProgressSlider.value) / 1000;
    setSliderFill(el.miniProgressSlider, ratio * 100);
  });
  el.miniProgressSlider.addEventListener("change", () => {
    isScrubbing = false;
    if (lastDurationValid()) {
      const targetSec = (Number(el.miniProgressSlider.value) / 1000) * lastDurSec;
      lastPosSec = targetSec;
      lastSyncAt = performance.now();
      ignoreRemoteTimeUntil = lastSyncAt + 900;
      syncDiscordPresence(true);
      rpc("seek", { sec: targetSec }).catch(console.error);
    }
  });
}

function lastDurationValid() {
  return lastDurSec > 0;
}

el.volumeSlider.addEventListener("input", () => {
  const v = Number(el.volumeSlider.value);
  updateVolumeUi(v);
  rpc("setVolume", { volume: v / 100 }).catch(console.error);
});

if (el.cinemaVolumeSlider) {
  el.cinemaVolumeSlider.addEventListener("input", () => {
    const v = Number(el.cinemaVolumeSlider.value);
    updateVolumeUi(v);
    rpc("setVolume", { volume: v / 100 }).catch(console.error);
  });
}

function toggleMuteVolume() {
  const cur = Number(el.volumeSlider.value || 0);
  const next = cur > 0 ? 0 : (lastNonZeroVolume > 0 ? lastNonZeroVolume : 100);
  el.volumeSlider.value = String(next);
  if (el.cinemaVolumeSlider) el.cinemaVolumeSlider.value = String(next);
  updateVolumeUi(next);
  rpc("setVolume", { volume: next / 100 }).catch(console.error);
}

if (el.btnVolMute) {
  el.btnVolMute.addEventListener("click", toggleMuteVolume);
}
if (el.btnCinemaVolMute) {
  el.btnCinemaVolMute.addEventListener("click", toggleMuteVolume);
}
const cinemaVolRowEl = document.querySelector(".cinema-volume-row");
if (cinemaVolRowEl) {
  cinemaVolRowEl.addEventListener(
    "wheel",
    (e) => {
      e.preventDefault();
      adjustVolumeBy(e.deltaY < 0 ? 5 : -5, false);
    },
    { passive: false }
  );
}
updateVolumeUi(Number(el.volumeSlider.value || 100));

// Render Helpers
function renderCards(items) {
  const playTitle = escapeHtml(t("card.playTitle"));
  const stationSubFallback = t("station.subtitle");
  const artistSubFallback = t("artist.genreFallback");
  return items
    .map((item, idx) => {
      const isArtist = item.type === "artists";
      const isStation = item.type === "stations" || item.type === "station";
      const sub = item.subtitle || (isStation ? stationSubFallback : isArtist ? artistSubFallback : "Apple Music");
      const artHtml = item.artwork
        ? `<img class="card-art" src="${escapeHtml(item.artwork)}" loading="lazy" alt="" />`
        : `<div class="card-art-placeholder">${escapeHtml((item.name || "?").slice(0, 1).toUpperCase())}</div>`;
      const badgeHtml = isStation
        ? `<span class="station-badge"><svg viewBox="0 0 24 24" width="11" height="11" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"><circle cx="12" cy="12" r="2"/><path d="M16.24 7.76a6 6 0 0 1 0 8.49m-8.48-.01a6 6 0 0 1 0-8.49"/></svg>${escapeHtml(t("search.stations"))}</span>`
        : "";
      const fabHtml = isArtist
        ? ""
        : `<button type="button" class="card-play-fab" title="${playTitle}" aria-label="${playTitle} ${escapeHtml(item.name)}" data-play-id="${escapeHtml(item.id)}" data-play-type="${escapeHtml(item.type)}" data-play-name="${escapeHtml(item.name)}">
          <svg aria-hidden="true" viewBox="0 0 24 24" width="18" height="18"><path fill="currentColor" d="M8 5v14l11-7z"/></svg>
        </button>`;
      return `
    <div class="media-card${isArtist ? " media-card-artist" : ""}${isStation ? " media-card-station" : ""}" style="--stagger-i: ${Math.min(idx, 14)}" data-id="${escapeHtml(item.id)}" data-type="${escapeHtml(item.type)}" data-name="${escapeHtml(item.name)}">
      <div class="card-art-wrap">
        <button type="button" class="card-art-btn" aria-label="${escapeHtml(item.name)}">
          ${artHtml}
        </button>
        ${badgeHtml}
        ${fabHtml}
      </div>
      <div class="card-meta-wrap">
        <div class="card-title">${escapeHtml(item.name)}</div>
        <div class="card-sub">${escapeHtml(sub)}</div>
      </div>
    </div>`;
    })
    .join("");
}

function getRowTrackData(row) {
  return {
    id: row.dataset.songId || "",
    catalogId: row.dataset.catalogId || "",
    type: row.dataset.songType || "songs",
    title: row.dataset.title || "",
    artist: row.dataset.artist || "",
  };
}

function isTrackRowCurrent(sid, cid) {
  return Boolean(
    (currentSongId && ((sid && sid === currentSongId) || (cid && cid === currentSongId))) ||
    (currentCatalogId && ((sid && sid === currentCatalogId) || (cid && cid === currentCatalogId)))
  );
}

function syncPlayingTrackHighlight() {
  document.querySelectorAll(".track-row").forEach((row) => {
    if (row.hasAttribute("data-q-idx")) return;
    row.classList.toggle("playing", isTrackRowCurrent(row.dataset.songId || "", row.dataset.catalogId || ""));
  });
}

const TRACK_ART_OVERLAY_HTML = `<span class="track-art-overlay" aria-hidden="true"><span class="track-play-ico"><svg viewBox="0 0 24 24" width="16" height="16"><path fill="currentColor" d="M8.5 5.14v13.72a.9.9 0 0 0 1.38.76l10.6-6.86a.9.9 0 0 0 0-1.52L9.88 4.38A.9.9 0 0 0 8.5 5.14z"/></svg></span><span class="track-eq"><i></i><i></i><i></i></span></span>`;

function renderSongRows(songs) {
  const moreTitle = escapeHtml(t("track.moreTitle"));
  const goArtistTitle = escapeHtml(t("menu.goToArtist"));
  return songs
    .map(
      (s, idx) => `
    <div class="track-row ${isTrackRowCurrent(s.id, s.catalogId) ? "playing" : ""}" style="--stagger-i: ${Math.min(idx, 16)}" data-song-id="${escapeHtml(s.id)}" data-catalog-id="${escapeHtml(s.catalogId || "")}" data-song-type="${escapeHtml(s.kind)}" data-title="${escapeHtml(s.title)}" data-artist="${escapeHtml(s.artist)}" data-idx="${idx}">
      <button type="button" class="track-art-wrap" aria-label="${escapeHtml(t("card.playTitle"))} ${escapeHtml(s.title)}">
        <img class="track-row-art" src="${escapeHtml(s.artworkSmall || s.artwork)}" loading="lazy" alt="" />
        ${TRACK_ART_OVERLAY_HTML}
      </button>
      <div class="track-row-main">
        <div class="track-row-title">${escapeHtml(s.title)}</div>
        <div class="track-row-artist">${s.artist ? `<button type="button" class="artist-link" title="${goArtistTitle}">${escapeHtml(s.artist)}</button>` : ""}</div>
      </div>
      <div class="track-row-album">${escapeHtml(s.album)}</div>
      <div class="track-row-dur">${formatTimeSec((s.durationMs || 0) / 1000)}</div>
      <button type="button" class="track-row-more" title="${moreTitle}" aria-label="${moreTitle}">
        <svg aria-hidden="true" viewBox="0 0 24 24" width="16" height="16" fill="currentColor"><circle cx="5" cy="12" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="19" cy="12" r="1.8"/></svg>
      </button>
    </div>`
    )
    .join("");
}

const songCollectionContextMap = new WeakMap();
const detailCache = new Map();
const lyricsCache = new Map();

function bindCardEvents(container) {
  if (!container || container.dataset.cardDelegated === "1") return;
  container.dataset.cardDelegated = "1";
  container.addEventListener("click", (e) => {
    const fab = e.target.closest(".card-play-fab");
    if (fab) {
      e.stopPropagation();
      if (fab.dataset.playType === "stations" || fab.dataset.playType === "station") {
        playStationCard(fab.dataset.playId, fab.dataset.playName || "");
      } else {
        rpc("playItem", { id: fab.dataset.playId, type: fab.dataset.playType }).catch(console.error);
      }
      return;
    }
    const card = e.target.closest(".media-card");
    if (card) {
      const cType = card.dataset.type || "";
      const artWrap = card.querySelector(".card-art-wrap");
      const artImg = card.querySelector(".card-art");
      const subNode = card.querySelector(".card-sub");
      const sourceCard = artWrap
        ? {
            id: card.dataset.id || "",
            type: cType,
            name: card.dataset.name || "",
            subtitle: subNode ? subNode.textContent || "" : "",
            artwork: artImg ? artImg.src || "" : "",
            rect: artWrap.getBoundingClientRect(),
            radius: getComputedStyle(artWrap).borderRadius || "12px",
            shadow: getComputedStyle(artWrap).boxShadow || "none",
          }
        : null;
      if (cType === "artists") {
        openArtist({ artistId: card.dataset.id, artistName: card.dataset.name, sourceCard });
      } else if (cType === "stations" || cType === "station") {
        playStationCard(card.dataset.id, card.dataset.name || "");
      } else {
        openCollection(cType, card.dataset.id, false, sourceCard);
      }
    }
  });
  container.addEventListener("contextmenu", (e) => {
    const card = e.target.closest(".media-card");
    if (!card || card.dataset.type === "artists") return;
    e.preventDefault();
    openItemActionMenu(
      { id: card.dataset.id, type: card.dataset.type, title: card.dataset.name },
      e.clientX,
      e.clientY,
      true
    );
  });
}

function bindSongEvents(container, collectionContext = null) {
  if (!container) return;
  songCollectionContextMap.set(container, collectionContext);
  if (container.dataset.songDelegated === "1") return;
  container.dataset.songDelegated = "1";
  container.addEventListener("click", (e) => {
    const artistBtn = e.target.closest(".artist-link");
    if (artistBtn) {
      e.stopPropagation();
      const row = artistBtn.closest(".track-row");
      if (!row) return;
      openArtist({
        artistName: row.dataset.artist || artistBtn.textContent || "",
        songCatalogId: row.dataset.catalogId || "",
        songId: row.dataset.songId || "",
      });
      return;
    }
    const moreBtn = e.target.closest(".track-row-more");
    if (moreBtn) {
      e.stopPropagation();
      const row = moreBtn.closest(".track-row");
      if (!row) return;
      const rect = moreBtn.getBoundingClientRect();
      openItemActionMenu(getRowTrackData(row), rect.right - 196, rect.bottom + 6, false, rect.left + rect.width / 2, rect.bottom);
      return;
    }
    const row = e.target.closest(".track-row");
    if (!row) return;
    const ctx = songCollectionContextMap.get(container) || null;
    if (ctx && ctx.mode === "trackList" && Array.isArray(ctx.ids) && ctx.ids.length) {
      rpc("playTrackList", {
        ids: ctx.ids,
        startWith: Number(row.dataset.idx || 0),
        shuffle: false,
      }).catch(console.error);
    } else if (ctx) {
      rpc("playItem", {
        id: ctx.id,
        type: ctx.type,
        startWith: Number(row.dataset.idx || 0),
        songId: row.dataset.songId || "",
        catalogId: row.dataset.catalogId || "",
        title: row.dataset.title || "",
        artist: row.dataset.artist || "",
      }).catch(console.error);
    } else {
      rpc("playItem", { id: row.dataset.songId, type: row.dataset.songType }).catch(console.error);
    }
  });
  container.addEventListener("contextmenu", (e) => {
    const row = e.target.closest(".track-row");
    if (!row) return;
    e.preventDefault();
    openItemActionMenu(getRowTrackData(row), e.clientX, e.clientY, false);
  });
}

function renderDetailData(d) {
  if (!d) return;
  currentDetailMode = "collection";
  lastDetailData = d;
  const isLibCol = String(d.type || "").startsWith("library-");
  const isAlbumCol = d.type === "albums" || d.type === "library-albums";
  const subText = d.subtitle || "Apple Music";
  const subHtml =
    isAlbumCol && d.subtitle
      ? `<button type="button" id="btn-detail-artist" class="artist-link artist-link-accent" title="${escapeHtml(t("menu.goToArtist"))}">${escapeHtml(d.subtitle)}</button>`
      : escapeHtml(subText);
  el.detailContent.innerHTML = `
      <div class="detail-hero">
        <img class="detail-art" src="${escapeHtml(d.artwork)}" alt="" />
        <div class="detail-info">
          <h1>${escapeHtml(d.name)}</h1>
          <div class="detail-sub">${subHtml}</div>
          ${d.description ? `<p class="detail-desc">${escapeHtml(d.description)}</p>` : ""}
          <div class="detail-actions">
            <button id="btn-play-collection" class="btn-play-all">${escapeHtml(t("detail.playAll"))}</button>
            <button id="btn-shuffle-collection" class="btn-shuffle-all">
              <svg viewBox="0 0 24 24" width="15" height="15"><path fill="currentColor" d="M10.59 9.17L5.41 4 4 5.41l5.17 5.17 1.42-1.41zM14.5 4l2.04 2.04L4 18.59 5.41 20 17.96 7.46 20 9.5V4h-5.5zm.33 9.41l-1.41 1.41 3.13 3.13L14.5 20H20v-5.5l-2.04 2.04-3.13-3.13z"/></svg>
              <span>${escapeHtml(t("detail.shuffleAll"))}</span>
            </button>
            <button id="btn-col-next" class="btn-secondary">${escapeHtml(t("menu.playNext"))}</button>
            ${!isLibCol ? `<button id="btn-col-lib" class="btn-secondary">${escapeHtml(t("menu.addToLibrary"))}</button>` : ""}
          </div>
        </div>
      </div>
      <div class="track-table" id="detail-tracks">${renderSongRows(d.tracks)}</div>
    `;
  const detailArtistBtn = document.getElementById("btn-detail-artist");
  if (detailArtistBtn) {
    detailArtistBtn.addEventListener("click", () => {
      openArtist({ artistName: d.subtitle, albumId: d.id });
    });
  }
  document.getElementById("btn-play-collection").addEventListener("click", () => {
    rpc("playItem", { id: d.id, type: d.type, startWith: 0, shuffle: false }).catch(console.error);
  });
  document.getElementById("btn-shuffle-collection").addEventListener("click", () => {
    rpc("playItem", {
      id: d.id,
      type: d.type,
      shuffle: true,
      trackCount: Array.isArray(d.tracks) ? d.tracks.length : 0,
    }).catch(console.error);
  });
  document.getElementById("btn-col-next").addEventListener("click", () => {
    performTrackAction("playNext", { id: d.id, type: d.type, title: d.name });
  });
  const libBtn = document.getElementById("btn-col-lib");
  if (libBtn) {
    libBtn.addEventListener("click", () => {
      performTrackAction("addToLibrary", { id: d.id, type: d.type, title: d.name });
    });
  }
  bindSongEvents(document.getElementById("detail-tracks"), { id: d.id, type: d.type });
  if (activeDetailFlyer && activeDetailFlyer.isActive()) {
    const freshArt = el.detailContent.querySelector(".detail-art");
    if (freshArt) activeDetailFlyer.retarget(freshArt);
  }
  updateTitlebarScrollTitle();
}

function renderArtistDetail(artist) {
  if (!artist) return;
  currentDetailMode = "artist";
  lastArtistData = artist;
  const topSongs = Array.isArray(artist.topSongs) ? artist.topSongs : [];
  const albums = Array.isArray(artist.albums) ? artist.albums : [];
  const singles = Array.isArray(artist.singles) ? artist.singles : [];
  const topSongIds = topSongs.map((s) => s.catalogId || s.id).filter(Boolean);
  const genresText =
    Array.isArray(artist.genres) && artist.genres.length ? artist.genres.join(" · ") : t("artist.genreFallback");
  const avatarHtml = artist.artwork
    ? `<img class="artist-avatar" src="${escapeHtml(artist.artwork)}" alt="" />`
    : `<div class="artist-avatar-fallback">${escapeHtml((artist.name || "?").slice(0, 1).toUpperCase())}</div>`;

  el.detailContent.innerHTML = `
      <div class="artist-hero">
        <div class="artist-avatar-wrap">${avatarHtml}</div>
        <div class="detail-info">
          <h1>${escapeHtml(artist.name)}</h1>
          <div class="artist-genres">${escapeHtml(genresText)}</div>
          ${artist.bio ? `<p class="artist-bio">${escapeHtml(artist.bio)}</p>` : ""}
          <div class="detail-actions">
            ${topSongIds.length ? `<button id="btn-artist-play-top" class="btn-play-all">${escapeHtml(t("artist.playTop"))}</button>` : ""}
            ${topSongIds.length > 1 ? `<button id="btn-artist-shuffle-top" class="btn-shuffle-all"><svg viewBox="0 0 24 24" width="15" height="15"><path fill="currentColor" d="M10.59 9.17L5.41 4 4 5.41l5.17 5.17 1.42-1.41zM14.5 4l2.04 2.04L4 18.59 5.41 20 17.96 7.46 20 9.5V4h-5.5zm.33 9.41l-1.41 1.41 3.13 3.13L14.5 20H20v-5.5l-2.04 2.04-3.13-3.13z"/></svg><span>${escapeHtml(t("detail.shuffleAll"))}</span></button>` : ""}
            ${artist.stationId ? `<button id="btn-artist-station" class="btn-secondary">${escapeHtml(t("artist.stationBtn"))}</button>` : ""}
          </div>
        </div>
      </div>
      ${topSongs.length ? `<div class="shelf artist-section"><h2 class="shelf-title">${escapeHtml(t("artist.topSongs"))}</h2><div class="track-table" id="artist-top-songs">${renderSongRows(topSongs)}</div></div>` : ""}
      ${albums.length ? `<div class="shelf artist-section"><h2 class="shelf-title">${escapeHtml(t("artist.albums"))}</h2><div class="card-grid" id="artist-albums-grid">${renderCards(albums)}</div></div>` : ""}
      ${singles.length ? `<div class="shelf artist-section"><h2 class="shelf-title">${escapeHtml(t("artist.singles"))}</h2><div class="card-grid" id="artist-singles-grid">${renderCards(singles)}</div></div>` : ""}
    `;

  const playTopBtn = document.getElementById("btn-artist-play-top");
  if (playTopBtn) {
    playTopBtn.addEventListener("click", () => {
      rpc("playTrackList", { ids: topSongIds, startWith: 0, shuffle: false }).catch(console.error);
    });
  }
  const shuffleTopBtn = document.getElementById("btn-artist-shuffle-top");
  if (shuffleTopBtn) {
    shuffleTopBtn.addEventListener("click", () => {
      rpc("playTrackList", { ids: topSongIds, shuffle: true }).catch(console.error);
    });
  }
  const stationBtn = document.getElementById("btn-artist-station");
  if (stationBtn) {
    stationBtn.addEventListener("click", () => {
      playStationCard(artist.stationId, artist.name);
    });
  }
  const topSongsEl = document.getElementById("artist-top-songs");
  if (topSongsEl) {
    bindSongEvents(topSongsEl, { mode: "trackList", ids: topSongIds });
  }
  const albumsGrid = document.getElementById("artist-albums-grid");
  if (albumsGrid) bindCardEvents(albumsGrid);
  const singlesGrid = document.getElementById("artist-singles-grid");
  if (singlesGrid) bindCardEvents(singlesGrid);
  if (activeDetailFlyer && activeDetailFlyer.isActive()) {
    const freshAvatar = el.detailContent.querySelector(".artist-avatar-wrap");
    if (freshAvatar) activeDetailFlyer.retarget(freshAvatar);
  }
  updateTitlebarScrollTitle();
}

let detailLoadSeq = 0;

async function openArtist({ artistId = "", artistName = "", songCatalogId = "", songId = "", albumId = "", sourceCard = null } = {}) {
  const cleanId = String(artistId || "").trim();
  const cleanName = String(artistName || "").trim();
  if (!cleanId && !cleanName && !songCatalogId && !songId && !albumId) return;

  const reqSeq = ++detailLoadSeq;
  switchView("detail", true, true, Boolean(sourceCard && sourceCard.rect), 0);
  currentDetailMode = "artist";
  const cacheKey = `${settings.language || "zh-TW"}|artist|${cleanId || cleanName.toLowerCase() || songCatalogId || albumId}`;
  const cached = detailCache.get(cacheKey);
  if (cached && Date.now() - cached.ts < 120000) {
    renderArtistDetail(cached.artist);
    if (sourceCard && sourceCard.rect) {
      const targetAvatar = el.detailContent.querySelector(".artist-avatar-wrap");
      if (targetAvatar) {
        activeDetailFlyer = nyxFlyArtwork(sourceCard.rect, sourceCard.radius, targetAvatar, sourceCard.artwork || cached.artist.artwork, 400, NYX_SPRING, sourceCard.shadow);
      }
    }
    return;
  }
  if (sourceCard && sourceCard.rect) {
    const avatarHtml = sourceCard.artwork
      ? `<img class="artist-avatar" src="${escapeHtml(sourceCard.artwork)}" alt="" />`
      : `<div class="artist-avatar-fallback">${escapeHtml((cleanName || "?").slice(0, 1).toUpperCase())}</div>`;
    el.detailContent.innerHTML = `
      <div class="artist-hero">
        <div class="artist-avatar-wrap">${avatarHtml}</div>
        <div class="detail-info">
          <h1>${escapeHtml(cleanName || sourceCard.name)}</h1>
          <div class="artist-genres">${escapeHtml(sourceCard.subtitle || t("artist.genreFallback"))}</div>
        </div>
      </div>
      <div class="skeleton-hint">${escapeHtml(t("artist.loading"))}</div>
    `;
    const targetAvatar = el.detailContent.querySelector(".artist-avatar-wrap");
    if (targetAvatar) activeDetailFlyer = nyxFlyArtwork(sourceCard.rect, sourceCard.radius, targetAvatar, sourceCard.artwork, 400, NYX_SPRING, sourceCard.shadow);
  } else {
    el.detailContent.innerHTML = `<div class="skeleton-hint">${escapeHtml(t("artist.loading"))}</div>`;
  }
  try {
    const res = await rpc("getArtistDetail", {
      artistId: cleanId,
      artistName: cleanName,
      songCatalogId,
      songId,
      albumId,
      lang: settings.language,
    });
    if (reqSeq !== detailLoadSeq) return;
    if (res && res.artist) {
      if (detailCache.size >= 24) {
        const firstKey = detailCache.keys().next().value;
        if (firstKey !== undefined) detailCache.delete(firstKey);
      }
      detailCache.set(cacheKey, { artist: res.artist, ts: Date.now() });
      if (res.artist.id) {
        detailCache.set(`${settings.language || "zh-TW"}|artist|${res.artist.id}`, { artist: res.artist, ts: Date.now() });
      }
      renderArtistDetail(res.artist);
    }
  } catch (err) {
    if (reqSeq !== detailLoadSeq) return;
    el.detailContent.innerHTML = `<div class="skeleton-hint">${escapeHtml(t("artist.notFound", { msg: err.message }))}</div>`;
  }
}

function invalidateCollectionCache(colId) {
  if (!colId) return;
  const suffix = `|${colId}`;
  for (const key of Array.from(detailCache.keys())) {
    if (key.endsWith(suffix)) detailCache.delete(key);
  }
}

async function openCollection(type, id, bypassCache = false, sourceCard = null) {
  if (type === "stations" || type === "station") {
    playStationCard(id, "");
    return;
  }
  if (type === "artists") {
    openArtist({ artistId: id, sourceCard });
    return;
  }
  const reqSeq = ++detailLoadSeq;
  switchView("detail", true, true, Boolean(sourceCard && sourceCard.rect), 0);
  currentDetailMode = "collection";
  const cacheKey = `${settings.language || "zh-TW"}|${type}|${id}`;
  const cached = !bypassCache ? detailCache.get(cacheKey) : null;
  if (cached && Date.now() - cached.ts < 90000) {
    renderDetailData(cached.detail);
    if (sourceCard && sourceCard.rect) {
      const targetArt = el.detailContent.querySelector(".detail-art");
      if (targetArt) {
        activeDetailFlyer = nyxFlyArtwork(sourceCard.rect, sourceCard.radius, targetArt, sourceCard.artwork || cached.detail.artwork, 400, NYX_SPRING, sourceCard.shadow);
      }
      const infoEl = el.detailContent.querySelector(".detail-info");
      if (infoEl) {
        infoEl.animate(
          [{ opacity: 0.25, transform: "translate3d(14px, 0, 0)" }, { opacity: 1, transform: "translate3d(0, 0, 0)" }],
          { duration: nyxDur(340), easing: NYX_SPRING }
        );
      }
    }
    return;
  }
  if (sourceCard && sourceCard.rect) {
    el.detailContent.innerHTML = `
      <div class="detail-hero">
        <img class="detail-art" src="${escapeHtml(sourceCard.artwork)}" alt="" />
        <div class="detail-info">
          <h1>${escapeHtml(sourceCard.name)}</h1>
          <div class="detail-sub">${escapeHtml(sourceCard.subtitle || "Apple Music")}</div>
        </div>
      </div>
      <div class="skeleton-hint">${escapeHtml(t("detail.loading"))}</div>
    `;
    const targetArt = el.detailContent.querySelector(".detail-art");
    if (targetArt) activeDetailFlyer = nyxFlyArtwork(sourceCard.rect, sourceCard.radius, targetArt, sourceCard.artwork, 400, NYX_SPRING, sourceCard.shadow);
    const infoEl = el.detailContent.querySelector(".detail-info");
    if (infoEl) {
      infoEl.animate(
        [{ opacity: 0.25, transform: "translate3d(14px, 0, 0)" }, { opacity: 1, transform: "translate3d(0, 0, 0)" }],
        { duration: nyxDur(340), easing: NYX_SPRING }
      );
    }
  } else {
    el.detailContent.innerHTML = `<div class="skeleton-hint">${escapeHtml(t("detail.loading"))}</div>`;
  }
  try {
    const res = await rpc("getCollectionDetail", { type, id, lang: settings.language, noCache: bypassCache });
    if (reqSeq !== detailLoadSeq) return;
    if (res && res.detail) {
      if (detailCache.size >= 24) {
        const firstKey = detailCache.keys().next().value;
        if (firstKey !== undefined) detailCache.delete(firstKey);
      }
      detailCache.set(cacheKey, { detail: res.detail, ts: Date.now() });
    }
    renderDetailData(res.detail);
  } catch (err) {
    if (reqSeq !== detailLoadSeq) return;
    el.detailContent.innerHTML = `<div class="skeleton-hint">${escapeHtml(t("detail.loadFailed", { msg: err.message }))}</div>`;
  }
}

let hasCachedHome = false;
let homeLiveLoaded = false;
let homeLoadedAuthed = false;
let homeFetching = false;
let libraryLiveLoaded = false;
let libraryFetching = false;
let lastHomeData = null;
let lastDetailData = null;
let lastArtistData = null;
let currentDetailMode = "collection";
let lastSearchData = null;
let lastAlbumsCount = null;
let lastSongsCount = null;
let lastSearchTerm = "";
let lastDiscordKey = "";
let lastDiscordStartSec = 0;
let discordPauseClearTimer = null;
let discordPauseExpired = false;
let lastDiscordTrackId = "";
const DISCORD_PAUSE_KEEP_MS = 5 * 60 * 1000;

function refreshDynamicLocaleLabels() {
  if (el.authLabel) {
    if (!engineState.ready) {
      el.authLabel.textContent = t("set.auth.connecting");
    } else {
      el.authLabel.textContent = engineState.authorized ? t("set.auth.connected") : t("set.auth.signInPrompt");
    }
  }
  if (typeof renderUserPill === "function" && el.userPillName) renderUserPill();
  if (el.libAlbumsCount && lastAlbumsCount !== null) {
    el.libAlbumsCount.textContent = t("lib.albumsCount", { count: lastAlbumsCount });
  }
  if (el.libSongsCount && lastSongsCount !== null) {
    el.libSongsCount.textContent = t("lib.songsCount", { count: lastSongsCount });
  }
  if (typeof renderRecentTracks === "function" && el.recentSongsCount) {
    renderRecentTracks();
  }
  if (el.searchSub && lastSearchTerm) {
    el.searchSub.textContent = t("search.sub", { term: lastSearchTerm });
  }
  if (el.sidebarPlaylists && !libraryPlaylists.length) {
    el.sidebarPlaylists.innerHTML = `<div class="sidebar-muted">${escapeHtml(t("nav.loginPlaylists"))}</div>`;
  }
  if (el.lyricsScroll && !lyricLines.length) {
    el.lyricsScroll.innerHTML = `<div class="lyrics-empty">${escapeHtml(currentSongId ? t("imm.lyricsUnavailable") : t("imm.lyricsEmptyIdle"))}</div>`;
  }
  if (lastHomeData) renderHomeData(lastHomeData);
  if (currentDetailMode === "artist" && lastArtistData) renderArtistDetail(lastArtistData);
  else if (lastDetailData) renderDetailData(lastDetailData);
  if (lastSearchData) renderSearchData(lastSearchData);
  else if (currentView === "search" && !lastSearchTerm && el.searchContent) {
    el.searchContent.innerHTML = `<div class="skeleton-hint">${escapeHtml(t("search.idleHint"))}</div>`;
  }
  syncDockLoveUi(false);
  updateTitlebarScrollTitle();
}

function renderHomeData(res) {
  if (!res) return;
  lastHomeData = res;
  const shelfHtml = (res.shelves || [])
    .map(
      (s) => `
      <div class="shelf">
        <h2 class="shelf-title">${escapeHtml(s.title)}</h2>
        <div class="card-grid">${renderCards(s.items)}</div>
      </div>`
    )
    .join("");

  const topAlbumHtml = (res.topAlbums || []).length
    ? `<div class="shelf"><h2 class="shelf-title">${escapeHtml(t("home.topAlbums"))}</h2><div class="card-grid">${renderCards(res.topAlbums)}</div></div>`
    : "";

  el.homeContent.innerHTML = shelfHtml + topAlbumHtml || `<div class="skeleton-hint">${escapeHtml(t("home.loginPrompt"))}</div>`;
  bindCardEvents(el.homeContent);

  el.chartsContent.innerHTML = `
      ${(res.topSongs || []).length ? `<div class="shelf"><h2 class="shelf-title">${escapeHtml(t("charts.topSongs"))}</h2><div class="track-table" id="charts-songs">${renderSongRows(res.topSongs)}</div></div>` : ""}
      ${(res.topPlaylists || []).length ? `<div class="shelf"><h2 class="shelf-title">${escapeHtml(t("charts.topPlaylists"))}</h2><div class="card-grid">${renderCards(res.topPlaylists)}</div></div>` : ""}
    `;
  bindCardEvents(el.chartsContent);
  const chartSongsEl = document.getElementById("charts-songs");
  if (chartSongsEl) bindSongEvents(chartSongsEl);
}

let recentTracks = [];
let recentFetching = false;

function getTrackDedupeKey(tr) {
  if (!tr) return "";
  const cid = String(tr.catalogId || "").trim();
  const id = String(tr.id || "").trim();
  return cid || id || `${String(tr.title || "").trim().toLowerCase()}|${String(tr.artist || "").trim().toLowerCase()}`;
}

function renderRecentTracks() {
  if (!el.recentSongsList || !el.recentSongsCount) return;
  el.recentSongsCount.textContent = t("lib.recentCount", { count: recentTracks.length });
  if (!recentTracks.length) {
    el.recentSongsList.innerHTML = `<div class="skeleton-hint">${escapeHtml(t("recent.empty"))}</div>`;
    return;
  }
  el.recentSongsList.innerHTML = renderSongRows(recentTracks);
  bindSongEvents(el.recentSongsList);
}

function recordRecentTrack(np) {
  if (!np || (!np.id && !np.title)) return;
  const entry = {
    id: np.id || np.catalogId || "",
    catalogId: np.catalogId || np.id || "",
    kind: np.kind || "songs",
    title: np.title || t("common.unknownSong"),
    artist: np.artist || "",
    album: np.album || "",
    durationMs: Number(np.durationMs || 0),
    artwork: np.artwork || "",
    artworkSmall: np.artworkSmall || np.artwork || "",
  };
  const key = getTrackDedupeKey(entry);
  const filtered = recentTracks.filter((item) => getTrackDedupeKey(item) !== key);
  recentTracks = [entry, ...filtered].slice(0, 60);
  writeLocalJson("nyx_cache_recent_tracks", recentTracks);
  renderRecentTracks();
}

function mergeServerRecentTracks(serverList) {
  if (!Array.isArray(serverList) || !serverList.length) return;
  const seen = new Set();
  const merged = [];
  for (const item of [...recentTracks, ...serverList]) {
    const key = getTrackDedupeKey(item);
    if (!key || seen.has(key)) continue;
    seen.add(key);
    merged.push(item);
    if (merged.length >= 60) break;
  }
  recentTracks = merged;
  writeLocalJson("nyx_cache_recent_tracks", recentTracks);
  renderRecentTracks();
}

async function refreshRecentTracks() {
  if (recentFetching || !engineState.authorized) return;
  recentFetching = true;
  try {
    const res = await rpc("getRecentTracks", { lang: settings.language });
    if (res && Array.isArray(res.tracks)) {
      mergeServerRecentTracks(res.tracks);
    }
  } catch (_) {
    // Keep existing local history on transient failure
  } finally {
    recentFetching = false;
  }
}

function renderLibraryData(res) {
  if (!res) return;
  libraryPlaylists = res.playlists || [];
  if (Array.isArray(res.recentTracks) && res.recentTracks.length) {
    mergeServerRecentTracks(res.recentTracks);
  }

  if (libraryPlaylists.length) {
    el.sidebarPlaylists.innerHTML = libraryPlaylists
      .map(
        (pl) => `
        <button class="nav-item" data-pl-id="${escapeHtml(pl.id)}" data-pl-type="${escapeHtml(pl.type)}">
          ${pl.artwork ? `<img class="playlist-thumb" src="${escapeHtml(pl.artwork)}" alt="" />` : `<span class="nav-ico"><svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><path d="M9 18V5l11-2v13"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="17.5" cy="16" r="2.5"/></svg></span>`}
          <span class="playlist-name">${escapeHtml(pl.name)}</span>
        </button>`
      )
      .join("");

    el.sidebarPlaylists.querySelectorAll(".nav-item").forEach((btn) => {
      btn.addEventListener("click", () => openCollection(btn.dataset.plType, btn.dataset.plId));
    });
  } else {
    el.sidebarPlaylists.innerHTML = `<div class="sidebar-muted">${escapeHtml(t("nav.loginPlaylists"))}</div>`;
  }

  lastAlbumsCount = (res.albums || []).length;
  el.libAlbumsCount.textContent = t("lib.albumsCount", { count: lastAlbumsCount });
  el.libAlbumsGrid.innerHTML = renderCards(res.albums || []);
  bindCardEvents(el.libAlbumsGrid);

  lastSongsCount = (res.songs || []).length;
  el.libSongsCount.textContent = t("lib.songsCount", { count: lastSongsCount });
  el.libSongsList.innerHTML = renderSongRows(res.songs || []);
  bindSongEvents(el.libSongsList);
}

function hydrateBootCaches() {
  const cachedHome = readLocalJson("nyx_cache_home");
  if (cachedHome && ((cachedHome.shelves || []).length || (cachedHome.topAlbums || []).length || (cachedHome.topSongs || []).length)) {
    hasCachedHome = true;
    renderHomeData(cachedHome);
  }
  const cachedLib = readLocalJson("nyx_cache_library");
  if (cachedLib && ((cachedLib.playlists || []).length || (cachedLib.albums || []).length || (cachedLib.songs || []).length)) {
    renderLibraryData(cachedLib);
  }
  const cachedRecent = readLocalJson("nyx_cache_recent_tracks");
  if (Array.isArray(cachedRecent) && cachedRecent.length) {
    recentTracks = cachedRecent.slice(0, 60);
  }
  renderRecentTracks();
}

async function loadHomeAndCharts(force = false) {
  if (homeFetching) return;
  if (homeLiveLoaded && !force) return;
  homeFetching = true;
  try {
    const authedAtCall = Boolean(engineState.authorized);
    const res = await rpc("getHome", { lang: settings.language });
    homeLiveLoaded = true;
    homeLoaded = true;
    if (authedAtCall) homeLoadedAuthed = true;
    renderHomeData(res);
    hasCachedHome = true;
    writeLocalJson("nyx_cache_home", {
      shelves: res.shelves || [],
      topAlbums: res.topAlbums || [],
      topSongs: res.topSongs || [],
      topPlaylists: res.topPlaylists || [],
    });
  } catch (err) {
    if (!hasCachedHome) {
      el.homeContent.innerHTML = `<div class="skeleton-hint">${escapeHtml(t("home.waitingEngine", { msg: err.message }))}</div>`;
    }
  } finally {
    homeFetching = false;
  }
}

async function loadLibrary(force = false) {
  if (libraryFetching) return;
  if (libraryLiveLoaded && !force) return;
  libraryFetching = true;
  try {
    const res = await rpc("getLibrary");
    libraryLiveLoaded = true;
    libraryLoaded = true;
    renderLibraryData(res);
    writeLocalJson("nyx_cache_library", {
      playlists: res.playlists || [],
      albums: res.albums || [],
      songs: res.songs || [],
    });
  } catch (_) {
    // Keep cached UI intact on transient errors
  } finally {
    libraryFetching = false;
  }
}

function renderSearchData(res) {
  if (!res) return;
  lastSearchData = res;
  const hasAny =
    (res.artists || []).length ||
    (res.songs || []).length ||
    (res.albums || []).length ||
    (res.playlists || []).length ||
    (res.stations || []).length;
  el.searchContent.innerHTML = `
        ${(res.artists || []).length ? `<div class="shelf"><h2 class="shelf-title">${escapeHtml(t("search.artists"))}</h2><div class="card-grid">${renderCards(res.artists)}</div></div>` : ""}
        ${(res.songs || []).length ? `<div class="shelf"><h2 class="shelf-title">${escapeHtml(t("search.songs"))}</h2><div class="track-table" id="search-songs">${renderSongRows(res.songs)}</div></div>` : ""}
        ${(res.albums || []).length ? `<div class="shelf"><h2 class="shelf-title">${escapeHtml(t("search.albums"))}</h2><div class="card-grid">${renderCards(res.albums)}</div></div>` : ""}
        ${(res.playlists || []).length ? `<div class="shelf"><h2 class="shelf-title">${escapeHtml(t("search.playlists"))}</h2><div class="card-grid">${renderCards(res.playlists)}</div></div>` : ""}
        ${(res.stations || []).length ? `<div class="shelf"><h2 class="shelf-title">${escapeHtml(t("search.stations"))}</h2><div class="card-grid">${renderCards(res.stations)}</div></div>` : ""}
        ${!hasAny ? `<div class="skeleton-hint">${escapeHtml(t("search.empty"))}</div>` : ""}
      `;
  bindCardEvents(el.searchContent);
  const sSongs = document.getElementById("search-songs");
  if (sSongs) bindSongEvents(sSongs);
}

// Live Global Search
let searchTimer = null;
el.searchInput.addEventListener("input", () => {
  const term = el.searchInput.value.trim();
  clearTimeout(searchTimer);
  if (!term) return;
  searchTimer = setTimeout(async () => {
    lastSearchTerm = term;
    switchView("search");
    el.searchSub.textContent = t("search.sub", { term });
    el.searchContent.innerHTML = `<div class="skeleton-hint">${escapeHtml(t("search.searching"))}</div>`;
    try {
      const res = await rpc("search", { term, lang: settings.language });
      renderSearchData(res);
    } catch (err) {
      el.searchContent.innerHTML = `<div class="skeleton-hint">${escapeHtml(t("search.failed", { msg: err.message }))}</div>`;
    }
  }, 380);
});

el.searchInput.addEventListener("keydown", (e) => {
  if (e.key === "Enter" && el.searchInput.value.trim()) {
    switchView("search");
  }
});

// Karaoke / Synced Lyrics Rendering
let cachedLyricNodes = [];
let cachedWordNodes = [];
let cachedAmbientImg = null;
let lastBakedKey = "";
let rebakeTimer = null;

function bakeAmbientCanvas() {
  const canvas = el.ambientImg;
  if (!canvas || !canvas.getContext || !cachedAmbientImg || !cachedAmbientImg.complete || !cachedAmbientImg.naturalWidth) {
    return;
  }
  const isLight = settings.theme === "light";
  const blurPx = Math.max(6, Math.round((Number(settings.blurStrength || 95) / 95) * 16));
  const key = `${currentArt}|${blurPx}|${isLight ? "L" : "D"}`;
  if (key === lastBakedKey) return;
  lastBakedKey = key;

  const ctx = canvas.getContext("2d");
  const w = canvas.width;
  const h = canvas.height;
  ctx.save();
  ctx.clearRect(0, 0, w, h);
  ctx.fillStyle = isLight ? "#eef2fa" : (latestArtworkBgColor || "#10121a");
  ctx.fillRect(0, 0, w, h);
  ctx.filter = isLight
    ? `blur(${blurPx}px) saturate(1.75) brightness(1.16) contrast(0.92)`
    : `blur(${blurPx}px) saturate(2.1) brightness(0.72)`;
  // Slightly overscan draw so blur edge clamping never causes dark vignette borders
  ctx.drawImage(cachedAmbientImg, -14, -14, w + 28, h + 28);
  if (isLight) {
    ctx.filter = "none";
    ctx.fillStyle = "rgba(246, 248, 254, 0.46)";
    ctx.fillRect(0, 0, w, h);
  }
  ctx.restore();
  canvas.classList.add("ready");
}

function scheduleAmbientRebake() {
  if (!cachedAmbientImg) return;
  clearTimeout(rebakeTimer);
  rebakeTimer = setTimeout(bakeAmbientCanvas, 60);
}

function renderLyricLines() {
  activeLyricIdx = -1;
  cachedLyricNodes = [];
  cachedWordNodes = [];
  if (!lyricLines.length) {
    el.lyricsScroll.innerHTML = `<div class="lyrics-empty">${escapeHtml(currentSongId ? t("imm.lyricsUnavailable") : t("imm.lyricsEmptyIdle"))}</div>`;
    syncMiniSubtitle();
    return;
  }

  const useKaraoke = Boolean(settings.karaokeLyrics);
  el.lyricsScroll.innerHTML = lyricLines
    .map((line, idx) => {
      const cls = ["lyric-line"];
      if (line.isAltVoice) cls.push("is-alt-voice");
      let mainHtml = "";
      if (useKaraoke && Array.isArray(line.words) && line.words.length > 0) {
        cls.push("has-words");
        mainHtml = line.words
          .map((w, wIdx) => `<span class="lyric-word" data-widx="${wIdx}">${escapeHtml(w.text)}</span>`)
          .join("");
      } else {
        mainHtml = escapeHtml(line.text);
      }
      let bgHtml = "";
      if (line.bgText) {
        if (useKaraoke && Array.isArray(line.bgWords) && line.bgWords.length > 0) {
          const bgSpans = line.bgWords
            .map((w, wIdx) => `<span class="lyric-word lyric-bg-word" data-bg-widx="${wIdx}">${escapeHtml(w.text)}</span>`)
            .join("");
          bgHtml = `<div class="lyric-bg-row">${bgSpans}</div>`;
        } else {
          bgHtml = `<div class="lyric-bg-row">${escapeHtml(line.bgText)}</div>`;
        }
      }
      return `<div class="${cls.join(" ")}" data-idx="${idx}">${mainHtml}${bgHtml}</div>`;
    })
    .join("");

  cachedLyricNodes = Array.from(el.lyricsScroll.querySelectorAll(".lyric-line"));
  cachedWordNodes = cachedLyricNodes.map((node) => ({
    main: Array.from(node.querySelectorAll(".lyric-word:not(.lyric-bg-word)")),
    bg: Array.from(node.querySelectorAll(".lyric-bg-word")),
  }));

  cachedLyricNodes.forEach((node) => {
    node.addEventListener("click", () => {
      const line = lyricLines[Number(node.dataset.idx)];
      if (line && typeof line.start === "number") {
        const targetSec = line.start / 1000;
        lastPosSec = targetSec;
        lastSyncAt = performance.now();
        ignoreRemoteTimeUntil = lastSyncAt + 900;
        renderPlaybackFrame();
        syncDiscordPresence(true);
        rpc("seek", { sec: targetSec }).catch(console.error);
      }
    });
  });
  renderPlaybackFrame();
}

async function fetchLyricsForSong(catalogId) {
  if (!catalogId) {
    lyricLines = [];
    cachedLyricNodes = [];
    cachedWordNodes = [];
    el.lyricsScroll.innerHTML = `<div class="lyrics-empty">${escapeHtml(t("imm.lyricsUnavailable"))}</div>`;
    syncMiniSubtitle();
    return;
  }
  if (lyricsCache.has(catalogId)) {
    lyricLines = lyricsCache.get(catalogId) || [];
    renderLyricLines();
    return;
  }
  el.lyricsScroll.innerHTML = `<div class="lyrics-empty">${escapeHtml(t("imm.lyricsLoading"))}</div>`;
  try {
    const res = await rpc("getLyrics", { catalogId });
    const lines = res.lines || [];
    if (lyricsCache.size >= 40) {
      const firstKey = lyricsCache.keys().next().value;
      if (firstKey !== undefined) lyricsCache.delete(firstKey);
    }
    lyricsCache.set(catalogId, lines);
    if (currentCatalogId === catalogId) {
      lyricLines = lines;
      renderLyricLines();
    }
  } catch {
    if (currentCatalogId === catalogId) {
      lyricLines = [];
      cachedLyricNodes = [];
      cachedWordNodes = [];
      el.lyricsScroll.innerHTML = `<div class="lyrics-empty">${escapeHtml(t("imm.lyricsError"))}</div>`;
    }
  }
}

function updateArtwork(url) {
  if (url === currentArt) return;
  currentArt = url;
  lastBakedKey = "";
  const hasUrl = Boolean(url);
  for (const [imgEl, phEl] of [
    [el.dockArtwork, el.dockPlaceholder],
    [el.immArtwork, el.immPlaceholder],
    [el.miniArtwork, el.miniPlaceholder],
    [el.cinemaArtwork, el.cinemaPlaceholder],
  ]) {
    if (!imgEl || !phEl) continue;
    if (hasUrl) {
      imgEl.src = url;
      imgEl.classList.remove("hidden");
      phEl.classList.add("hidden");
    } else {
      imgEl.classList.add("hidden");
      phEl.classList.remove("hidden");
    }
  }
  if (hasUrl) {
    const bgUrl = url.replace(/\/\d+x\d+bb\./, "/160x160bb.");
    const img = new Image();
    img.onload = () => {
      if (currentArt === url) {
        cachedAmbientImg = img;
        bakeAmbientCanvas();
      }
    };
    img.src = bgUrl;
  } else {
    cachedAmbientImg = null;
    el.ambientImg.classList.remove("ready");
  }
}

function syncDiscordPresence(force = false) {
  const enabled = Boolean(settings.discordRpc);
  const clientId = String(settings.discordClientId || "").trim();
  const playing = Boolean(engineState.playing);
  const np = engineState.nowPlaying || null;
  const trackId = np ? String(np.id || np.title || "") : "";

  if (playing || !enabled || !np) {
    discordPauseExpired = false;
    if (discordPauseClearTimer) {
      clearTimeout(discordPauseClearTimer);
      discordPauseClearTimer = null;
    }
  } else {
    if (trackId !== lastDiscordTrackId) {
      discordPauseExpired = false;
      if (discordPauseClearTimer) {
        clearTimeout(discordPauseClearTimer);
        discordPauseClearTimer = null;
      }
    }
    if (!discordPauseExpired && !discordPauseClearTimer) {
      discordPauseClearTimer = setTimeout(() => {
        discordPauseClearTimer = null;
        discordPauseExpired = true;
        syncDiscordPresence(true);
      }, DISCORD_PAUSE_KEEP_MS);
    }
  }
  lastDiscordTrackId = trackId;

  const estPosSec = playing ? lastPosSec + (performance.now() - lastSyncAt) / 1000 : lastPosSec;
  const posSec = Math.max(0, lastDurSec > 0 ? Math.min(estPosSec, lastDurSec) : estPosSec);
  const startEpoch = playing ? Math.round(Date.now() / 1000 - posSec) : 0;
  const showTrack = Boolean(enabled && np && (playing || !discordPauseExpired));
  const key = !enabled
    ? `off|${clientId}`
    : !showTrack
      ? `clear|${clientId}`
      : `${playing ? "play" : "pause"}|${clientId}|${trackId}|${np.title}|${np.artist}`;

  if (!force && key === lastDiscordKey) {
    if (!enabled || !playing || Math.abs(startEpoch - lastDiscordStartSec) <= 3) {
      return;
    }
  }
  lastDiscordKey = key;
  lastDiscordStartSec = startEpoch;

  const rawArt = showTrack && np && np.artwork ? String(np.artwork) : "";
  const artworkUrl = rawArt ? rawArt.replace(/\/\d+x\d+bb\./, "/300x300bb.") : "";

  invoke("update_discord_rpc", {
    enabled,
    clientId,
    playing: Boolean(playing && showTrack),
    title: showTrack ? (np.title || "") : "",
    artist: showTrack ? (np.artist || "") : "",
    album: showTrack ? (np.album || "") : "",
    artworkUrl,
    positionSec: posSec,
    durationSec: lastDurSec || 0,
  }).catch(() => {});
}

let lastAuthSig = "";
let lastNowPlayingMetaSig = "";

// Listen to Engine State Events
listen("engine-state", (event) => {
  const st = event.payload || {};
  if (!st.ready) {
    if (!engineState.ready) {
      el.authLabel.textContent = t("set.auth.loading");
    }
    return;
  }

  const wasPlaying = Boolean(engineState.playing);
  const prevSongId = currentSongId;
  engineState = st;
  if ((st.userName && st.userName !== cachedProfile.name) || (st.userAvatar && st.userAvatar !== cachedProfile.avatar)) {
    cachedProfile = {
      name: st.userName || cachedProfile.name || "",
      avatar: st.userAvatar || cachedProfile.avatar || "",
    };
    writeLocalJson("nyx_cache_profile", cachedProfile);
  }
  const authSig = `${st.authorized ? 1 : 0}|${lastAppliedLang}`;
  if (authSig !== lastAuthSig) {
    lastAuthSig = authSig;
    el.authDot.classList.toggle("ok", Boolean(st.authorized));
    el.authLabel.textContent = st.authorized ? t("set.auth.connected") : t("set.auth.signInPrompt");
    if (el.btnLogout) el.btnLogout.classList.toggle("hidden", !st.authorized);
  }
  if (st.engineMode === "native") {
    renderEngineStatusUi({
      mode: "native",
      nativeInstalled: true,
      nativeConnected: Boolean(st.nativeConnected),
      nativeVersion: st.agentVersion || lastEngineStatus?.nativeVersion || null,
      authorized: Boolean(st.authorized),
      storefront: st.storefront || "tw",
      sampleRate: st.sampleRate || null,
      bitDepth: st.bitDepth || null,
      audioFormat: st.audioFormat || null,
    });
  }
  renderUserPill();

  if (!homeLiveLoaded || (st.authorized && !homeLoadedAuthed)) {
    loadHomeAndCharts(true);
  }
  if (st.authorized) {
    if (awaitingLogin) {
      awaitingLogin = false;
      invoke("set_engine_visible", { visible: false }).catch(() => {});
      homeLoadedAuthed = false;
      libraryLiveLoaded = false;
      loadHomeAndCharts(true);
    }
    if (!libraryLiveLoaded) loadLibrary(true);
  }

  const playing = Boolean(st.playing);
  document.body.classList.toggle("is-playing", playing);
  el.iconPlay.classList.toggle("hidden", playing);
  el.iconPause.classList.toggle("hidden", !playing);
  el.miniIconPlay.classList.toggle("hidden", playing);
  el.miniIconPause.classList.toggle("hidden", !playing);
  if (el.cinemaIconPlay) el.cinemaIconPlay.classList.toggle("hidden", playing);
  if (el.cinemaIconPause) el.cinemaIconPause.classList.toggle("hidden", !playing);
  const shufOn = Boolean(st.shuffleMode);
  const repOn = Boolean(st.repeatMode);
  el.btnShuffle.classList.toggle("active", shufOn);
  el.btnShuffle.setAttribute("aria-pressed", String(shufOn));
  el.btnRepeat.classList.toggle("active", repOn);
  el.btnRepeat.setAttribute("aria-pressed", String(repOn));
  if (el.btnCinemaShuffle) {
    el.btnCinemaShuffle.classList.toggle("active", shufOn);
    el.btnCinemaShuffle.setAttribute("aria-pressed", String(shufOn));
  }
  if (el.btnCinemaRepeat) {
    el.btnCinemaRepeat.classList.toggle("active", repOn);
    el.btnCinemaRepeat.setAttribute("aria-pressed", String(repOn));
  }

  const nowPerf = performance.now();
  const incomingPos = Number(st.positionSec || 0);
  const incomingDur = Number(st.durationSec || 0);
  const incomingSongId = st.nowPlaying ? st.nowPlaying.id : "";
  const isSameSong = Boolean(incomingSongId && incomingSongId === prevSongId);

  lastDurSec = incomingDur;

  if (!isSameSong || !playing || !wasPlaying) {
    lastPosSec = incomingPos;
    lastSyncAt = nowPerf;
  } else if (nowPerf >= ignoreRemoteTimeUntil) {
    const estPos = lastPosSec + (nowPerf - lastSyncAt) / 1000;
    const drift = incomingPos - estPos;
    // Prevent coarse MusicKit currentPlaybackTime updates from pulling the lyric clock backwards
    if (Math.abs(drift) > 1.25) {
      lastPosSec = incomingPos;
      lastSyncAt = nowPerf;
    } else if (drift > 0.08) {
      lastPosSec = estPos + drift * 0.35;
      lastSyncAt = nowPerf;
    }
  }

  if (
    typeof st.volume === "number" &&
    document.activeElement !== el.volumeSlider &&
    document.activeElement !== el.cinemaVolumeSlider
  ) {
    const volPct = Math.round(st.volume * 100);
    el.volumeSlider.value = String(volPct);
    if (el.cinemaVolumeSlider) el.cinemaVolumeSlider.value = String(volPct);
    updateVolumeUi(volPct);
  }

  const np = st.nowPlaying;
  if (immActionsEl) immActionsEl.classList.toggle("hidden", !np);
  const npTitle = np ? (np.title || t("common.unknownSong")) : "";
  const npArtist = np ? (np.artist || "—") : "";
  const npAlbum = np ? (np.album || "") : "";
  const metaSig = np ? `${np.id || ""}|${npTitle}|${npArtist}|${npAlbum}` : "";
  if (metaSig !== lastNowPlayingMetaSig) {
    lastNowPlayingMetaSig = metaSig;
    if (np) {
      const hasArtist = Boolean(np.artist);
      el.dockTitle.textContent = npTitle;
      el.dockArtist.textContent = npArtist;
      el.dockArtist.classList.toggle("artist-clickable", hasArtist);
      el.dockArtist.title = hasArtist ? t("menu.goToArtist") : "";
      el.immTitle.textContent = npTitle;
      el.immArtist.textContent = npArtist;
      el.immArtist.classList.toggle("artist-clickable", hasArtist);
      el.immArtist.title = hasArtist ? t("menu.goToArtist") : "";
      el.immAlbum.textContent = npAlbum;
      if (el.cinemaTitle) el.cinemaTitle.textContent = npTitle;
      if (el.cinemaArtist) {
        el.cinemaArtist.textContent = npArtist;
        el.cinemaArtist.classList.toggle("artist-clickable", hasArtist);
        el.cinemaArtist.title = hasArtist ? t("menu.goToArtist") : "";
      }
      if (el.cinemaAlbum) el.cinemaAlbum.textContent = npAlbum;
      el.miniTitle.textContent = npTitle;
      lastMiniLyricText = "";
      syncMiniSubtitle();
    }
  }
  if (np) {
    if (np.bgColor && np.bgColor !== latestArtworkBgColor) {
      latestArtworkBgColor = np.bgColor;
      applyAccentColor();
    }
    updateArtwork(np.artwork || "");

    if (np.id !== currentSongId) {
      currentSongId = np.id;
      currentCatalogId = np.catalogId || np.id;
      recordRecentTrack(np);
      syncPlayingTrackHighlight();
      fetchSongRating(np);
      fetchLyricsForSong(currentCatalogId);
    }
  }

  if (Array.isArray(st.queue)) {
    const qSig = st.queue.map((q) => `${q.id}:${q.isCurrent ? 1 : 0}`).join(",");
    if (qSig !== lastQueueSig) {
      lastQueueSig = qSig;
      const goArtistTitle = escapeHtml(t("menu.goToArtist"));
      const moreTitle = escapeHtml(t("track.moreTitle"));
      el.queueScroll.innerHTML = st.queue
        .map(
          (q) => `
        <div class="track-row ${q.isCurrent ? "playing" : ""}" data-song-id="${escapeHtml(q.id)}" data-catalog-id="${escapeHtml(q.catalogId || "")}" data-song-type="${escapeHtml(q.kind || "songs")}" data-title="${escapeHtml(q.title)}" data-artist="${escapeHtml(q.artist)}" data-q-idx="${q.queueIndex}">
          <button type="button" class="track-art-wrap" aria-label="${escapeHtml(t("card.playTitle"))} ${escapeHtml(q.title)}">
            <img class="track-row-art" src="${escapeHtml(q.artworkSmall || q.artwork)}" alt="" />
            ${TRACK_ART_OVERLAY_HTML}
          </button>
          <div class="track-row-main">
            <div class="track-row-title">${escapeHtml(q.title)}</div>
            <div class="track-row-artist">${q.artist ? `<button type="button" class="artist-link" title="${goArtistTitle}">${escapeHtml(q.artist)}</button>` : ""}</div>
          </div>
          <div class="track-row-album">${escapeHtml(q.album)}</div>
          <div class="track-row-dur">${formatTimeSec((q.durationMs || 0) / 1000)}</div>
          <button type="button" class="track-row-more" title="${moreTitle}">
            <svg viewBox="0 0 24 24" width="16" height="16" fill="currentColor"><circle cx="5" cy="12" r="1.8"/><circle cx="12" cy="12" r="1.8"/><circle cx="19" cy="12" r="1.8"/></svg>
          </button>
        </div>`
        )
        .join("");
      el.queueScroll.querySelectorAll(".track-row").forEach((row) => {
        const artistBtn = row.querySelector(".artist-link");
        if (artistBtn) {
          artistBtn.addEventListener("click", (e) => {
            e.stopPropagation();
            openArtist({
              artistName: row.dataset.artist || artistBtn.textContent || "",
              songCatalogId: row.dataset.catalogId || "",
              songId: row.dataset.songId || "",
            });
          });
        }
        const moreBtn = row.querySelector(".track-row-more");
        if (moreBtn) {
          moreBtn.addEventListener("click", (e) => {
            e.stopPropagation();
            const rect = moreBtn.getBoundingClientRect();
            openItemActionMenu(getRowTrackData(row), rect.right - 196, rect.bottom + 6, false, rect.left + rect.width / 2, rect.bottom);
          });
        }
        row.addEventListener("contextmenu", (e) => {
          e.preventDefault();
          openItemActionMenu(getRowTrackData(row), e.clientX, e.clientY, false);
        });
        row.addEventListener("click", () => {
          rpc("playQueueIndex", { index: Number(row.dataset.qIdx) }).catch(console.error);
        });
      });
    }
  }
  renderPlaybackFrame();
  syncDiscordPresence(false);
  ensureTickLoop();
});

// Smart Playback & Word-Level Karaoke Sync Loop (sleeps automatically when paused or minimized)
let tickRafId = 0;
let lastFrameAt = 0;
let lastRenderedCurText = "";
let lastRenderedTotText = "";
let lastRenderedSliderVal = "";
let lastRenderedMiniPct = "";
let lastMiniLyricText = "";

function syncMiniSubtitle(posMsOverride = null) {
  if (!el.miniArtist) return;
  const fallbackArtist = engineState.nowPlaying ? (engineState.nowPlaying.artist || "—") : "";
  if (isMiniMode && settings.miniLyrics && lyricLines.length) {
    const posMs =
      posMsOverride !== null
        ? posMsOverride
        : (engineState.playing ? lastPosSec + (performance.now() - lastSyncAt) / 1000 : lastPosSec) * 1000;
    let idx = -1;
    for (let i = 0; i < lyricLines.length; i++) {
      const start = lyricLines[i].start;
      if (typeof start === "number" && start <= posMs + 140) {
        idx = i;
      } else if (typeof start === "number" && start > posMs + 140) {
        break;
      }
    }
    const lineText = idx >= 0 && lyricLines[idx] && lyricLines[idx].text ? String(lyricLines[idx].text).trim() : "";
    if (lineText) {
      if (lastMiniLyricText !== lineText) {
        lastMiniLyricText = lineText;
        el.miniArtist.textContent = lineText;
      }
      el.miniArtist.classList.add("is-lyric");
      return;
    }
  }
  el.miniArtist.classList.remove("is-lyric");
  if (lastMiniLyricText !== fallbackArtist) {
    lastMiniLyricText = fallbackArtist;
    el.miniArtist.textContent = fallbackArtist;
  }
}
let lyricTargetScrollTop = 0;
let lyricSmoothScrollPos = 0;
let lyricScrollActive = false;
let userManualLyricScrollUntil = 0;
let scrollSettleUntil = 0;

if (el.lyricsScroll) {
  const pauseAutoScroll = () => {
    userManualLyricScrollUntil = performance.now() + 2500;
    lyricScrollActive = false;
  };
  el.lyricsScroll.addEventListener("wheel", pauseAutoScroll, { passive: true });
  el.lyricsScroll.addEventListener("pointerdown", pauseAutoScroll, { passive: true });
}

function updateLyricScrollTarget(instant = false) {
  if (!el.lyricsScroll || activeLyricIdx < 0 || !cachedLyricNodes[activeLyricIdx]) return;
  const container = el.lyricsScroll;
  const node = cachedLyricNodes[activeLyricIdx];
  const target = Math.max(0, node.offsetTop - container.clientHeight * 0.44 + node.offsetHeight * 0.5);
  lyricTargetScrollTop = target;
  if (instant) {
    lyricSmoothScrollPos = target;
    container.scrollTop = target;
    lyricScrollActive = false;
  } else if (performance.now() >= userManualLyricScrollUntil) {
    lyricSmoothScrollPos = container.scrollTop;
    lyricScrollActive = true;
    scrollSettleUntil = performance.now() + 850;
    ensureTickLoop();
  }
}

function renderPlaybackFrame() {
  const now = performance.now();
  const dt = lastFrameAt ? Math.min(0.05, Math.max(0.001, (now - lastFrameAt) / 1000)) : 0.016;
  lastFrameAt = now;
  const estSec = engineState.playing ? lastPosSec + (now - lastSyncAt) / 1000 : lastPosSec;
  const clamped = lastDurSec > 0 ? Math.min(estSec, lastDurSec) : estSec;

  if (!isScrubbing) {
    const ratio = lastDurSec > 0 ? Math.min(1, clamped / lastDurSec) : 0;
    if (isMiniMode) {
      const miniVal = String(Math.round(ratio * 1000));
      if (miniVal !== lastRenderedMiniPct && el.miniProgressSlider) {
        lastRenderedMiniPct = miniVal;
        el.miniProgressSlider.value = miniVal;
        setSliderFill(el.miniProgressSlider, ratio * 100);
      }
    } else {
      const curStr = formatTimeSec(clamped);
      if (curStr !== lastRenderedCurText) {
        lastRenderedCurText = curStr;
        el.timeCur.textContent = curStr;
        if (el.cinemaTimeCur) el.cinemaTimeCur.textContent = curStr;
      }
      const totStr = showRemainingTime && lastDurSec > 0
        ? `-${formatTimeSec(Math.max(0, lastDurSec - clamped))}`
        : formatTimeSec(lastDurSec);
      if (totStr !== lastRenderedTotText) {
        lastRenderedTotText = totStr;
        el.timeTot.textContent = totStr;
        if (el.cinemaTimeTot) el.cinemaTimeTot.textContent = totStr;
      }
      const sliderVal = String(Math.round(ratio * 1000));
      if (sliderVal !== lastRenderedSliderVal) {
        lastRenderedSliderVal = sliderVal;
        el.progressSlider.value = sliderVal;
        setSliderFill(el.progressSlider, ratio * 100);
        if (el.cinemaProgressSlider) {
          el.cinemaProgressSlider.value = sliderVal;
          setSliderFill(el.cinemaProgressSlider, ratio * 100);
        }
      }
    }
  }

  if (isMiniMode) {
    syncMiniSubtitle(clamped * 1000);
  }

  if ((immersiveOpen || (cinemaOpen && !cinemaRightCollapsed)) && lyricLines.length && cachedLyricNodes.length && !isMiniMode) {
    const posMs = clamped * 1000;
    let nextIdx = -1;
    for (let i = 0; i < lyricLines.length; i++) {
      const start = lyricLines[i].start;
      if (typeof start === "number" && start <= posMs + 140) {
        nextIdx = i;
      } else if (typeof start === "number" && start > posMs + 140) {
        break;
      }
    }

    if (nextIdx !== activeLyricIdx) {
      const prevIdx = activeLyricIdx;
      activeLyricIdx = nextIdx;
      for (let idx = 0; idx < cachedLyricNodes.length; idx++) {
        const node = cachedLyricNodes[idx];
        const isActive = idx === activeLyricIdx;
        const isNear = activeLyricIdx >= 0 && Math.abs(idx - activeLyricIdx) === 1;
        node.classList.toggle("active", isActive);
        node.classList.toggle("near-active", isNear);
        // Reset word progress cleanly on inactive lines
        if (!isActive && cachedWordNodes[idx]) {
          const allWords = [...(cachedWordNodes[idx].main || []), ...(cachedWordNodes[idx].bg || [])];
          const resetVal = idx < activeLyricIdx ? "114%" : "-14%";
          for (const wNode of allWords) {
            if (wNode._prog !== resetVal) {
              wNode._prog = resetVal;
              wNode.style.setProperty("--wprog", resetVal);
            }
            wNode._state = idx < activeLyricIdx ? 2 : 0;
            wNode.classList.toggle("word-done", idx < activeLyricIdx);
            wNode.classList.remove("word-active");
          }
        }
      }
      updateLyricScrollTarget(prevIdx === -1);
    }

    // Damped spring scroll interpolation at full monitor refresh rate
    if (lyricScrollActive && now >= userManualLyricScrollUntil) {
      const diff = lyricTargetScrollTop - lyricSmoothScrollPos;
      if (Math.abs(diff) < 0.6) {
        el.lyricsScroll.scrollTop = lyricTargetScrollTop;
        lyricScrollActive = false;
      } else {
        const preset = getAnimPreset();
        const springRate = preset === "fast" ? 13.5 : preset === "full" ? 6.4 : 8.2;
        const step = 1 - Math.exp(-dt * springRate);
        lyricSmoothScrollPos += diff * step;
        el.lyricsScroll.scrollTop = lyricSmoothScrollPos;
      }
    }

    // Animate feathered word-by-word karaoke sweep inside active line (lead + backing vocals)
    if (settings.karaokeLyrics && activeLyricIdx >= 0) {
      const sweepWords = (wordList, nodes) => {
        if (!Array.isArray(wordList) || !nodes) return;
        for (let wIdx = 0; wIdx < wordList.length; wIdx++) {
          const wNode = nodes[wIdx];
          if (!wNode) continue;
          const w = wordList[wIdx];
          const ws = w.start ?? 0;
          const we = w.end ?? ws + 250;
          let prog;
          let state;
          if (posMs >= we) {
            prog = "114%";
            state = 2;
          } else if (posMs >= ws) {
            const p = -14 + Math.max(0, Math.min(1, (posMs - ws) / Math.max(40, we - ws))) * 128;
            prog = `${p.toFixed(1)}%`;
            state = 1;
          } else {
            prog = "-14%";
            state = 0;
          }
          if (wNode._prog !== prog) {
            wNode._prog = prog;
            wNode.style.setProperty("--wprog", prog);
          }
          if (wNode._state !== state) {
            wNode._state = state;
            wNode.classList.toggle("word-done", state === 2);
            wNode.classList.toggle("word-active", state === 1);
          }
        }
      };
      const activeLineData = lyricLines[activeLyricIdx];
      const wordGroup = cachedWordNodes[activeLyricIdx];
      if (activeLineData && wordGroup) {
        sweepWords(activeLineData.words, wordGroup.main);
        sweepWords(activeLineData.bgWords, wordGroup.bg);
      }
    }
  }
}

// Adaptive Playback & Karaoke Sync Loop (60fps only for active immersive lyrics, 4Hz for scrubber, 0Hz when paused/hidden)
let tickIntervalId = 0;

function needHighFpsLoop(now) {
  return !document.hidden && (
    ((immersiveOpen || (cinemaOpen && !cinemaRightCollapsed)) && lyricLines.length > 0 && engineState.playing && !isMiniMode) ||
    (lyricScrollActive && now < scrollSettleUntil)
  );
}

function stopTickTimers() {
  if (tickRafId) {
    cancelAnimationFrame(tickRafId);
    tickRafId = 0;
  }
  if (tickIntervalId) {
    clearInterval(tickIntervalId);
    tickIntervalId = 0;
  }
}

function tick() {
  tickRafId = 0;
  const now = performance.now();
  if (!needHighFpsLoop(now)) {
    ensureTickLoop();
    return;
  }
  renderPlaybackFrame();
  tickRafId = requestAnimationFrame(tick);
}

function ensureTickLoop() {
  const now = performance.now();
  if (document.hidden) {
    stopTickTimers();
    return;
  }
  if (needHighFpsLoop(now)) {
    if (tickIntervalId) {
      clearInterval(tickIntervalId);
      tickIntervalId = 0;
    }
    if (!tickRafId) {
      lastFrameAt = now;
      tickRafId = requestAnimationFrame(tick);
    }
  } else if (engineState.playing) {
    if (tickRafId) {
      cancelAnimationFrame(tickRafId);
      tickRafId = 0;
    }
    if (!tickIntervalId) {
      lastFrameAt = now;
      tickIntervalId = setInterval(() => {
        if (document.hidden || !engineState.playing) {
          ensureTickLoop();
          return;
        }
        renderPlaybackFrame();
      }, 250);
    }
  } else {
    stopTickTimers();
  }
}

document.addEventListener("visibilitychange", () => {
  document.body.classList.toggle("page-hidden", document.hidden);
  if (!document.hidden) {
    if (!cinemaOpen && !cinemaMorphTimer) {
      document.body.classList.remove("cinema-open", "cinema-morphing", "cinema-capsule-hidden", "cinema-hide-dock-sources", "cinema-hide-imm-sources");
      if (el.cinemaOverlay) el.cinemaOverlay.classList.remove("open", "morphing", "closing");
      syncOverlayInert();
    }
    renderPlaybackFrame();
  }
  ensureTickLoop();
});

// Auto-Updater State & Actions
let currentAppVersion = "0.2.3";
let availableUpdate = null;
let updateBannerDismissed = false;
let updaterUiState = { stage: "idle", version: "", pct: null, downloaded: 0, error: "" };

function renderUpdateStatus() {
  if (el.appVersionBadge) {
    el.appVersionBadge.textContent = `v${currentAppVersion}`;
  }
  const st = updaterUiState;
  const isChecking = st.stage === "checking";
  const isDownloading = st.stage === "downloading";
  const isInstalling = st.stage === "installing";
  const isBusy = isChecking || isDownloading || isInstalling;

  if (el.btnCheckUpdate) {
    el.btnCheckUpdate.disabled = isBusy;
    el.btnCheckUpdate.textContent = isChecking ? t("set.checkingBtn") : t("set.checkUpdateBtn");
  }
  if (el.btnInstallUpdate) {
    el.btnInstallUpdate.classList.toggle("hidden", !availableUpdate || isBusy);
    el.btnInstallUpdate.disabled = isBusy;
    el.btnInstallUpdate.textContent = t("set.installUpdateBtn");
  }
  if (el.btnBannerInstall) {
    el.btnBannerInstall.disabled = isDownloading || isInstalling;
    el.btnBannerInstall.textContent = isDownloading && st.pct !== null
      ? `${st.pct}%`
      : isInstalling
        ? "..."
        : t("update.bannerInstall");
  }
  if (el.updateBanner) {
    const showBanner = Boolean(availableUpdate) && !updateBannerDismissed;
    el.updateBanner.classList.toggle("hidden", !showBanner);
    if (showBanner && el.updateBannerText && availableUpdate) {
      el.updateBannerText.textContent = t("update.bannerText", { version: availableUpdate.version });
    }
  }
  if (el.updateProgressWrap && el.updateProgressFill) {
    const showProg = isDownloading || isInstalling;
    el.updateProgressWrap.classList.toggle("hidden", !showProg);
    if (isInstalling) {
      el.updateProgressFill.style.width = "100%";
    } else if (isDownloading) {
      el.updateProgressFill.style.width = st.pct !== null ? `${st.pct}%` : "45%";
    } else {
      el.updateProgressFill.style.width = "0%";
    }
  }
  if (el.updateStatusDesc) {
    let msg = t("set.updateStatus.idle");
    if (st.stage === "checking") msg = t("set.updateStatus.checking");
    else if (st.stage === "upToDate") msg = t("set.updateStatus.upToDate", { version: currentAppVersion });
    else if (st.stage === "available") msg = t("set.updateStatus.available", { version: st.version });
    else if (st.stage === "downloading") {
      msg = st.pct !== null
        ? t("set.updateStatus.downloading", { pct: st.pct })
        : t("set.updateStatus.downloadingBytes", { mb: (st.downloaded / (1024 * 1024)).toFixed(1) });
    } else if (st.stage === "installing") msg = t("set.updateStatus.installing");
    else if (st.stage === "error") msg = t("set.updateStatus.error", { msg: st.error });
    el.updateStatusDesc.textContent = msg;
  }
}

async function runUpdateCheck(silent = false) {
  if (updaterUiState.stage === "checking" || updaterUiState.stage === "downloading" || updaterUiState.stage === "installing") return;
  updaterUiState = { stage: "checking", version: "", pct: null, downloaded: 0, error: "" };
  renderUpdateStatus();
  try {
    const info = await invoke("check_for_update");
    if (info && info.version) {
      availableUpdate = info;
      updateBannerDismissed = false;
      updaterUiState = { stage: "available", version: info.version, pct: null, downloaded: 0, error: "" };
      renderUpdateStatus();
      showToast(t("toast.updateAvailable", { version: info.version }));
    } else {
      availableUpdate = null;
      updaterUiState = { stage: "upToDate", version: currentAppVersion, pct: null, downloaded: 0, error: "" };
      renderUpdateStatus();
      if (!silent) showToast(t("toast.upToDate", { version: currentAppVersion }));
    }
  } catch (err) {
    const msg = err && err.message ? err.message : String(err || "Unknown error");
    if (silent) {
      updaterUiState = { stage: "idle", version: "", pct: null, downloaded: 0, error: "" };
      renderUpdateStatus();
    } else {
      updaterUiState = { stage: "error", version: "", pct: null, downloaded: 0, error: msg };
      renderUpdateStatus();
      showToast(t("toast.updateFailed", { msg }), true);
    }
  }
}

async function runInstallUpdate() {
  if (updaterUiState.stage === "downloading" || updaterUiState.stage === "installing") return;
  updaterUiState = { stage: "downloading", version: availableUpdate?.version || "", pct: 0, downloaded: 0, error: "" };
  renderUpdateStatus();
  try {
    await invoke("install_update");
  } catch (err) {
    const msg = err && err.message ? err.message : String(err || "Unknown error");
    updaterUiState = { stage: "error", version: "", pct: null, downloaded: 0, error: msg };
    renderUpdateStatus();
    showToast(t("toast.updateFailed", { msg }), true);
  }
}

listen("nyx-update-progress", (event) => {
  const p = event.payload || {};
  if (p.stage === "installing") {
    updaterUiState = { ...updaterUiState, stage: "installing", pct: 100 };
    renderUpdateStatus();
  } else if (p.stage === "downloading") {
    const downloaded = Number(p.downloaded || 0);
    const total = typeof p.total === "number" && p.total > 0 ? p.total : null;
    const pct = total ? Math.max(0, Math.min(100, Math.round((downloaded / total) * 100))) : null;
    updaterUiState = { ...updaterUiState, stage: "downloading", downloaded, pct };
    renderUpdateStatus();
  }
});

if (el.btnCheckUpdate) el.btnCheckUpdate.addEventListener("click", () => runUpdateCheck(false));
if (el.btnInstallUpdate) el.btnInstallUpdate.addEventListener("click", () => runInstallUpdate());
if (el.btnBannerInstall) el.btnBannerInstall.addEventListener("click", () => runInstallUpdate());
if (el.btnBannerDismiss) {
  el.btnBannerDismiss.addEventListener("click", () => {
    updateBannerDismissed = true;
    renderUpdateStatus();
  });
}

let lastEngineStatus = null;

function formatNativeQuality(st) {
  if (!st) return "";
  const parts = [];
  if (st.audioFormat) parts.push(String(st.audioFormat).toUpperCase());
  if (st.bitDepth && st.sampleRate) {
    const khz = Number(st.sampleRate) >= 1000 ? `${(Number(st.sampleRate) / 1000).toFixed(1).replace(/\.0$/, "")} kHz` : `${st.sampleRate} Hz`;
    parts.push(`${st.bitDepth}-bit / ${khz}`);
  } else if (st.sampleRate) {
    const khz = Number(st.sampleRate) >= 1000 ? `${(Number(st.sampleRate) / 1000).toFixed(1).replace(/\.0$/, "")} kHz` : `${st.sampleRate} Hz`;
    parts.push(khz);
  }
  return parts.join(" · ");
}

function renderEngineStatusUi(info) {
  if (!info) return;
  lastEngineStatus = { ...(lastEngineStatus || {}), ...info };
  const isNative = lastEngineStatus.mode !== "web";
  document.querySelectorAll(".engine-choice").forEach((btn) => {
    const active = btn.dataset.engineMode === (isNative ? "native" : "web");
    btn.classList.toggle("active", active);
    btn.setAttribute("aria-pressed", String(active));
  });
  if (el.authDesc) {
    el.authDesc.textContent = isNative ? t("set.auth.descNative") : t("set.auth.desc");
  }
  if (el.nativeStatusRow) el.nativeStatusRow.classList.toggle("hidden", !isNative);
  if (el.nativeTokenRow) el.nativeTokenRow.classList.toggle("hidden", !isNative);

  if (el.nativeStatusDesc && isNative) {
    const ver = lastEngineStatus.nativeVersion ? ` · v${lastEngineStatus.nativeVersion}` : "";
    const qual = formatNativeQuality(lastEngineStatus);
    const qualSuffix = qual ? ` · ${qual}` : "";
    if (lastEngineStatus.nativeConnected) {
      el.nativeStatusDesc.textContent = `${t("set.nativeStatusReady")}${ver}${qualSuffix}`;
    } else if (lastEngineStatus.nativeInstalled) {
      el.nativeStatusDesc.textContent = `${t("set.nativeStatusStandby")}${ver}`;
    } else {
      el.nativeStatusDesc.textContent = t("set.nativeStatusMissing");
    }
  }
}

async function refreshEngineStatus() {
  try {
    const info = await invoke("get_engine_status");
    renderEngineStatusUi(info);
  } catch (_) {}
}

document.querySelectorAll(".engine-choice").forEach((btn) => {
  btn.addEventListener("click", async () => {
    const mode = btn.dataset.engineMode === "web" ? "web" : "native";
    if (lastEngineStatus && lastEngineStatus.mode === mode) return;
    try {
      const info = await invoke("set_engine_mode", { mode });
      renderEngineStatusUi(info);
      showToast(mode === "native" ? t("toast.engineSwitchedNative") : t("toast.engineSwitchedWeb"));
      homeLiveLoaded = false;
      homeLoadedAuthed = false;
      libraryLiveLoaded = false;
      if (mode === "native") {
        rpc("getState").catch(() => {});
      }
    } catch (err) {
      showErrorToast(err && err.message ? err.message : String(err));
    }
  });
});

if (el.btnTestNative) {
  el.btnTestNative.addEventListener("click", async () => {
    el.btnTestNative.disabled = true;
    try {
      const info = await invoke("test_native_agent");
      renderEngineStatusUi(info);
      showToast(t("toast.nativeConnected"));
    } catch (err) {
      showErrorToast(err && err.message ? err.message : String(err));
      refreshEngineStatus();
    } finally {
      el.btnTestNative.disabled = false;
    }
  });
}

if (el.btnSaveToken && el.setUserToken) {
  el.btnSaveToken.addEventListener("click", async () => {
    const rawToken = el.setUserToken.value.trim();
    if (!rawToken) return;
    el.btnSaveToken.disabled = true;
    try {
      const info = await invoke("save_native_user_token", { rawToken });
      el.setUserToken.value = "";
      renderEngineStatusUi(info);
      showToast(t("toast.tokenSaved"));
      homeLiveLoaded = false;
      homeLoadedAuthed = false;
      libraryLiveLoaded = false;
      await loadHomeAndCharts(true);
      await loadLibrary(true);
    } catch (err) {
      showErrorToast(err && err.message ? err.message : String(err));
    } finally {
      el.btnSaveToken.disabled = false;
    }
  });
}

listen("native-login-done", () => {
  awaitingLogin = false;
  refreshEngineStatus();
  homeLiveLoaded = false;
  homeLoadedAuthed = false;
  libraryLiveLoaded = false;
  loadHomeAndCharts(true);
  loadLibrary(true);
});

// Pause continuous ambient CSS drift when the Nyx window loses focus to save GPU power
window.addEventListener("blur", () => document.body.classList.add("window-unfocused"));
window.addEventListener("focus", () => document.body.classList.remove("window-unfocused"));

applySettings();
hydrateBootCaches();
renderUserPill();
renderPlaybackFrame();
ensureTickLoop();
refreshEngineStatus();
invoke("get_app_version")
  .then((ver) => {
    if (ver) {
      currentAppVersion = String(ver);
      renderUpdateStatus();
    }
  })
  .catch(() => {});
setTimeout(() => {
  rpc("getState").catch(() => {});
}, 250);
setTimeout(() => {
  if (settings.autoCheckUpdate) {
    runUpdateCheck(true);
  }
}, 5000);
setTimeout(() => {
  rpc("getState").catch((err) => {
    if (!engineState.ready) {
      el.authLabel.textContent = t("set.auth.connecting");
      if (!hasCachedHome) {
        el.homeContent.innerHTML = `<div class="skeleton-hint">${escapeHtml(t("home.engineNotReady", { msg: err.message }))}</div>`;
      }
    }
  });
}, 3000);
