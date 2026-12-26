<div align="center">

# Nyx

在 Windows 上聽 Apple Music 和 Spotify 的桌面播放器。<br>
兩個平台放在同一個視窗，有逐字歌詞、桌面歌詞和兩種介面風格。

[![最新版本](https://img.shields.io/github/v/release/LonelyChord/Nyx?style=flat-square&color=blue&label=%E6%9C%80%E6%96%B0%E7%89%88%E6%9C%AC)](https://github.com/LonelyChord/Nyx/releases/latest)
[![Windows 10 / 11](https://img.shields.io/badge/Windows-10%20%2F%2011-0078D6?style=flat-square)](https://github.com/LonelyChord/Nyx/releases/latest)

**[下載最新版本](https://github.com/LonelyChord/Nyx/releases/latest)**

<img src="docs/lyrics.jpg" alt="Nyx 的歌詞畫面：左邊是專輯封面，右邊的歌詞逐字亮起，下方有中文翻譯" width="860">

</div>

## 特色

- **兩個平台，一個視窗**：Apple Music 和 Spotify 隨時切換，首頁、搜尋、資料庫和播放列表都在裡面。
- **無損音質**：Apple Music 支援無損、高解析無損和空間音訊；Spotify 最高 24-bit/44.1kHz。
- **逐字歌詞**：歌詞跟著歌聲一個字一個字亮起，外語歌可以顯示繁體中文翻譯，時間對不上也能微調。
- **桌面歌詞**：把歌詞放在其他視窗上方。鎖定後滑鼠會直接點到後面，不會擋到你做事。
- **好整理的待播清單**：拖曳調整順序，也能一次選好幾首移到前面或移除。
- **迷你播放器**：縮成永遠在最上層的小視窗。
- **睡眠定時器**：幾分鐘後，或播完這首歌就暫停。
- **照你的習慣調整**：介面風格、深淺色、主題色、字體、歌詞排版、快捷鍵和畫面更新率都能改。
- **和 Windows 配合**：支援鍵盤媒體鍵、系統媒體控制、系統匣背景播放、開機啟動和 Discord 狀態。

## 畫面

| 首頁 | 待播清單 |
| :---: | :---: |
| <img src="docs/home.jpg" alt="玻璃風格的首頁"> | <img src="docs/queue.jpg" alt="待播清單"> |
| **「月相」風格的歌曲頁** | **「月相」風格的淺色首頁** |
| <img src="docs/moon.jpg" alt="月相風格的歌曲頁，月亮會隨歌曲進度變圓"> | <img src="docs/moon-light.jpg" alt="月相風格的淺色首頁"> |

<div align="center">
<img src="docs/desktop-lyrics.jpg" alt="桌面歌詞" width="620"><br>
桌面歌詞
</div>

<sub>截圖裡的歌曲、歌手、歌詞和封面都是為了示範編的。</sub>

## 開始使用

### 1. 確認你有這些

| 想聽 | 需要 |
| --- | --- |
| Apple Music | Apple Music 訂閱，以及 Microsoft Store 的官方 Apple Music |
| Spotify | Spotify Premium |

只用其中一個平台也可以。介面目前只有繁體中文。

### 2. 下載並開啟

1. 到 [下載頁](https://github.com/LonelyChord/Nyx/releases/latest)，下載 `Nyx-Native-` 開頭的 zip 檔。
2. 解壓縮到你想放的資料夾，不需要安裝。
3. 執行 `nyx-native.exe`。

第一次開啟時，Windows 可能會顯示「Windows 已保護您的電腦」，因為 Nyx 沒有購買程式簽章。確認檔案是從本專案的下載頁取得後，按「其他資訊」，再按「仍要執行」。

### 3. 登入

登入都在 Nyx 的「外觀與設定」→「帳號與音質」。

**Apple Music**

1. 先打開官方的 Apple Music 登入，隨便播一首歌，確定能播。
2. 回到 Nyx，展開「Apple Music 設定」，按「登入 Apple Music」。

**Spotify**

1. 展開「Spotify 設定」，按「登入 Spotify」，在瀏覽器完成登入。
2. 要播放無損音質，需要一組 Soloist API Key。按「取得 Key」會打開 Spotify 開發者後台，取得後貼回 Nyx，按「啟用無損播放」。Nyx 會自動從 Spotify 下載官方的播放引擎 Soloist。
3. 第一次使用時，用連著同一個區域網路的 Spotify App，把播放裝置選成「Nyx Soloist」，就完成配對了。

## 快捷鍵

| 按鍵 | 功能 | 按鍵 | 功能 |
| --- | --- | --- | --- |
| `Space` | 播放或暫停 | `Ctrl` + `L` | 歌曲頁 |
| `Ctrl` + `←` / `→` | 上一首／下一首 | `Ctrl` + `D` | 桌面歌詞 |
| `←` / `→` | 倒退／快轉 5 秒 | `Ctrl` + `J` | 回到目前歌詞 |
| `↑` / `↓` | 調整音量 | `Ctrl` + `M` | 迷你播放器 |
| `M` | 靜音 | `F11` | 全螢幕 |
| `S` / `R` | 隨機播放／循環播放 | `Ctrl` + `F` | 搜尋 |
| `Q` | 待播清單 | `Ctrl` + `B` | 收合或展開側欄 |
| `Alt` + `←` | 返回上一頁 | `Ctrl` + `Tab` | 切換 Apple Music／Spotify |

大部分按鍵都能在「外觀與設定」→「快捷鍵」改成你習慣的。

## 常見問題

<details>
<summary><b>可以和官方的 Apple Music 同時開著嗎？</b></summary>

不行。兩者共用同一個播放引擎，Nyx 連線時會關閉官方 App。要用官方 App 時，請先在系統匣圖示按右鍵，完全結束 Nyx。
</details>

<details>
<summary><b>更新 Apple Music 之後，Nyx 連不上或不能播？</b></summary>

先完全結束 Nyx，在官方 App 播放任意一首歌，再重新開啟 Nyx。如果還是不行，可能是新版 Apple Music 改了內部介面，請到 [Issues](https://github.com/LonelyChord/Nyx/issues) 回報，並附上 Apple Music 的版本。
</details>

<details>
<summary><b>關掉視窗後音樂還在播？</b></summary>

這是預設行為，Nyx 會縮到系統匣繼續播放。可以在「外觀與設定」→「一般」關掉。要完全結束，請在系統匣圖示按右鍵。
</details>

<details>
<summary><b>覺得耗電或風扇變大聲？</b></summary>

到「外觀與設定」→「外觀與動態」，把「畫面更新率」調低，也可以關掉「背景緩慢流動」。
</details>

<details>
<summary><b>我的登入資料會傳到哪裡？</b></summary>

登入資料存在你電腦的 `%APPDATA%\com.bocchi.applemusic.custom`，只用來連線 Apple 和 Spotify，沒有 Nyx 自己的伺服器。請不要把這個資料夾分享給別人。

找歌詞時，Nyx 會把歌名、歌手這類歌曲資訊送到歌詞來源查詢，包括 Apple、AMLL、網易雲音樂、QQ 音樂和 LRCLIB。開啟 Discord 狀態時，正在聽的歌會顯示在你的 Discord 上，可以在「一般」關掉。
</details>

<details>
<summary><b>怎麼更新和移除？</b></summary>

Nyx 啟動時會檢查新版本，按「立即更新」就會自動更新。

要移除的話，先關掉「開機時自動啟動」並完全結束 Nyx，再刪掉程式資料夾。想連設定和快取一起清掉，再刪除 `%APPDATA%\com.bocchi.applemusic.custom` 和 `%LOCALAPPDATA%\Nyx`。
</details>

## 回報問題

歡迎到 [Issues](https://github.com/LonelyChord/Nyx/issues) 告訴我。附上這些會比較好找原因：Nyx 版本、Windows 版本、用的是 Apple Music 還是 Spotify，以及怎麼操作會發生。截圖前請先遮住帳號資訊。

## 自己編譯

Nyx 用 Rust、Win32 和 Direct2D 寫成，沒有使用網頁框架。需要 [Rust](https://rustup.rs/) 和 Visual Studio 的 C++ 建置工具。

```powershell
git clone https://github.com/LonelyChord/Nyx.git
cd Nyx/nyx-native
cargo build --release
```

完成後的程式在 `nyx-native/target/release/nyx-native.exe`。舊的 Tauri 版可以從 `v0.2.8` 標籤取得。

## 聲明

Nyx 是個人製作的非官方程式，和 Apple Inc.、Spotify AB 沒有任何關聯，也沒有得到它們的授權或認可。Nyx 不提供音樂，你需要有自己的訂閱，並自行確認使用方式符合各平台的服務條款。

第三方元件的授權請見 [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md)。
