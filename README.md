<div align="center">

# Nyx

Windows 上的 Apple Music 與 Spotify 桌面播放器，以 Rust 和 Direct2D 打造的原生程式。

[![Release](https://img.shields.io/github/v/release/LonelyChord/Nyx?style=flat-square&color=blue)](https://github.com/LonelyChord/Nyx/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows-0078D6?style=flat-square&logo=windows)](https://github.com/LonelyChord/Nyx/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-native-B7410E?style=flat-square&logo=rust)](./nyx-native)

[下載最新版本](https://github.com/LonelyChord/Nyx/releases/latest) · [回報問題](https://github.com/LonelyChord/Nyx/issues)

</div>

---

## 功能

- **兩個平台，一個介面**：Apple Music 與 Spotify 隨時切換，首頁、搜尋、資料庫、專輯與播放列表都在同一個視窗
- **無損播放**：Apple Music 支援 ALAC 與空間音訊；Spotify 搭配官方 Soloist，最高支援 24-bit/44.1kHz
- **資料庫與播放列表**：排序與篩選專輯和歌曲；建立、重新命名、刪除播放列表，加入或移除歌曲
- **待播清單**：拖曳調整順序、移除歌曲，也能從單曲建立相似歌曲電台
- **逐字歌詞**：歌詞隨歌聲逐字亮起，可顯示繁體中文翻譯、逐首微調時間，並有全螢幕播放畫面
- **迷你播放器**：縮成永遠在最上層的小視窗，邊做事邊控制音樂
- **睡眠定時器**：設定幾分鐘後，或播完這首歌就暫停
- **外觀**：玻璃與「月相」兩種介面風格，各有深色與淺色，可跟隨 Windows 設定；隨封面變換的色彩與光暈背景，可更換中文與英文字體
- **系統整合**：鍵盤媒體鍵、Windows 媒體控制、系統匣背景播放、開機自動啟動、Discord 狀態
- **自動更新**：啟動時檢查新版本，按一下就能更新

## 安裝

1. 到 [Releases](https://github.com/LonelyChord/Nyx/releases/latest) 下載最新的 `Nyx-Native-…-win-x64.zip`。
2. 解壓縮後執行 `nyx-native.exe`。請讓 `amp_proxy.dll` 和它留在同一個資料夾。

### 播放 Apple Music

需要 Apple Music 訂閱，並先從 Microsoft Store 安裝官方的 Apple Music、登入帳號。之後在 Nyx 的「外觀與設定」登入即可。

### 播放 Spotify

需要 Spotify Premium。在「外觀與設定」登入 Spotify，再貼上 [Spotify 開發者後台](https://developer.spotify.com/dashboard)的 Soloist API Key，就能播放無損音質。

## 快捷鍵

| 按鍵 | 功能 |
| --- | --- |
| `Space` | 播放／暫停 |
| `Ctrl` + `←` / `→` | 上一首／下一首 |
| `←` / `→` | 倒退／快轉 5 秒 |
| `↑` / `↓` | 調整音量 |
| `Ctrl` + `F` | 搜尋 |
| `Ctrl` + `L` | 歌詞畫面 |
| `Q` | 待播清單 |
| `S` / `R` | 隨機播放／循環播放 |
| `M` | 靜音 |
| `Ctrl` + `M` | 迷你播放器 |
| `Ctrl` + `B` | 收合或展開側欄 |
| `Ctrl` + `Tab` | 切換 Apple Music／Spotify |
| `Alt` + `←` | 返回上一頁 |
| `F11` | 全螢幕播放畫面 |

## 常見問題

**可以和官方的 Apple Music 同時開著嗎？**
不行。兩者共用同一個播放引擎，Nyx 連線時會關閉官方 App。要用官方 App 時，請先在系統匣圖示按右鍵，完全結束 Nyx。

**更新 Apple Music 之後，Nyx 一直停在「正在連線…」？**
請先完全結束 Nyx，在官方 App 播放任意一首歌，再重新開啟 Nyx。

## 開發與編譯

需要 Rust 與 Visual Studio C++ 建置工具。

```powershell
cargo build --release --manifest-path nyx-native/Cargo.toml
```

| 資料夾 | 內容 |
| --- | --- |
| `nyx-native` | 目前的版本 |
| `nyx-gpui` | GPUI 介面的實驗版 |
| `src-tauri`、`ui` | 舊的 Tauri 版 |

第三方元件的授權請見 [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md)。

## 聲明

Nyx 是非官方的第三方開源專案，與 Apple Inc. 及 Spotify AB 沒有任何關聯。使用前需要有效的個人訂閱帳號。
