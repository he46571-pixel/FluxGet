# FluxGet 極流下載器 — 開發變更紀錄 (CHANGELOG)

## [v0.2.0] - 2026-11-26（各大平臺影音下載 ＋ IDM 串流嗅探浮動按鈕 ＋ 批次下載與效能極致版）

### 新增各大主流串流影音平臺下載引擎 (`crates/fluxget-core/src/media.rs`)
- **多平臺深度整合**：整合 `yt-dlp` 與 `ffmpeg`，支援 YouTube (4K/1080p/純音訊)、Bilibili (高清分段/彈幕/字幕)、TikTok、X/Twitter、Instagram、Facebook、Twitch、Vimeo 及通用 HLS (`.m3u8`)、DASH (`.mpd`) 串流抓取。
- **Windows 防黑視窗靜默調用**：底層進程強制注入 `CREATE_NO_WINDOW (0x08000000)`，徹底杜絕下載或探測時彈出 CMD 黑視窗。
- **Windows 繁中環境防亂碼注入**：強制設定 `PYTHONUTF8=1` 與 `PYTHONIOENCODING=utf-8`，徹底杜絕日文、特殊符號與 Emoji 檔名在 Windows CP950 環境下崩潰。
- **智慧格式策展與音訊精準估算**：提供清晰直覺的格式卡片選擇（4K、2K、1080p、720p 及最佳純音訊），兩階段精準計算視訊與音訊合併容量。

### 新增 IDM 風格 Chrome / Microsoft Edge 串流影音嗅探與浮動下載按鈕 (`browser-extension/`)
- **動態多媒體嗅探（Stream Sniffing）**：擴充套件透過 `chrome.webRequest` 與動態 DOM 監聽，自動識別網頁播放的 `.m3u8`、`.mpd`、`.mp4` 串流，並在擴充套件圖示上即時顯示嗅探資源徽章計數。
- **Shadow DOM 浮動下載按鈕**：仿造 IDM 經典交互，在影片播放器角落注入原生膠囊風格下載按鈕，隔離宿主 CSS 樣式，並具備 400ms rAF 節流監聽避免畫面頻繁重繪。
- **狀態持久化**：嗅探紀錄寫入 `chrome.storage.session`，解決 Background Service Worker 閒置被瀏覽器休眠重啟後嗅探清單丟失的問題。
- **一鍵註冊腳本**：升級 `install-windows-host.ps1`，自動識別主程式候選路徑，無 BOM UTF-8 編碼免管理員權限一鍵註冊。

### 新增進階批次下載、過期連結換網址續傳與專業管理體驗
- **3 分頁整合新增下載視窗**：包含「直接下載」、「影音解析（帶即時縮圖與格式卡片）」與「批次下載（支援 `[01-10]` 數字區間語法自動展開）」。
- **過期連結換網址續傳 (`update_task_url`)**：針對 Google Drive、OneDrive、各類網盤限時 Token，連結失效時直接輸入新網址，無縫繼承既有分段進度繼續下載。
- **右鍵上下文選單與批量操作列**：支援多選任務暫停、恢復、刪除、開啟檔案（Windows URL 協定安全防護）、開啟資料夾（`explorer.exe /select` 精準選中目標檔案）與複製連結。

### 效能極致優化與防禦性邊界修復
- **512KB 靜態 BufferPool**：磁碟寫入層引入複用緩衝區，消除高速多線程下載時頻繁的堆記憶體配置與 GC 抖動。
- **怠速自適應 10Hz 遙測**：無活躍任務時自動進入靜默節能模式，達成 0% 額外背景 CPU 與 IPC 負擔。
- **虛擬滾動列表**：進階表格整合 `@tanstack/react-virtual`，千個任務流暢 60 FPS 渲染。
- **13 項關鍵邊界防禦修復**：全面修復單影片解析播放清單參數誤帶、已刪除任務被影音完成回呼死者復活之原子旗標防護、冷啟動影音攔截事件緩衝隊列等 13 項細節問題，全量通過 `npm run build`、`cargo test`（5/5 測試合格）及 `cargo check --workspace` 驗證。

### 全新 Apple macOS 雙模設計系統與版面全面升級
- **Mac 經典紅黃綠交通燈視窗控制鈕**：頂欄左側內建關閉（`#ff5f56`）、最小化（`#febc2e`）、縮放（`#28c840`）三色按鈕，懸停浮現 `✕`、`−`、`＋` 經典符號，並結合原生視窗拖曳移動。
- **macOS 雙模式色盤與毛玻璃材質**：Space Gray 太空灰毛玻璃（深色）與 Signature Silver 銀白冰霜（淺色），搭配官方 Apple System Blue（`#007AFF` / `#0A84FF`）與高飽和狀態色。
- **Apple 系統字型與平滑排印**：全面採用 `-apple-system, BlinkMacSystemFont, "SF Pro Text", "SF Pro Display"` 與 SF Mono 字型棧。
- **macOS 膠囊分段控件、Squircle 圓角微光卡片、Apple 側邊欄（Source List）與 Sheet 彈窗**。
- **雙風格一鍵無縫切換**：頂欄與偏好設定視窗提供「🍎 Apple macOS 風格」與「🪟 Windows 11 Fluent 風格」一鍵即時切換，並自動持久化使用者喜好。

## [v0.1.0] - 2026-11-25（首發完整版）

### 新增核心引擎 (`crates/fluxget-core`)
- **多線程動態工作竊取（Dynamic Work-Stealing）**：支援 `1 ～ 64` 條併發 HTTP `Range` (`206 Partial Content`) 連線，透過 `AtomicU64` 即時縮小慢速線程終點並對半切分支援（對齊 4 KB 邊界），無須中斷既有連線。
- **四道防伺服器封鎖機制（Anti-Ban Protection）**：
  1. `1 → 4 → 8 → 16 → 32 → 64` 階梯式平滑升檔（Gradual Ramp-up，每階間隔 `180ms`）。
  2. `HTTP 429 / 503` 自動折半降檔煞車與指數退避重試（Auto-Fallback）。
  3. `HostPool` 單一來源網域總連線池上限保護。
  4. 依檔案大小自動配額線程數（支援進階手動強制覆寫）。
- **零合併稀疏檔磁碟層**：Windows NTFS `FSCTL_SET_SPARSE` 稀疏檔預配置 ＋ 每線程 `256 KB` 合併寫入緩衝區 ＋ 無鎖偏移寫入（Windows `seek_write` / Unix `write_at`），徹底消除大檔案 99% 合併卡死問題。
- **SQLite WAL 斷點續傳與雜湊校驗**：每 `500ms` 持久化分段偏移量，支援 `If-Range: <ETag>` 安全續傳與下載完成串流 `SHA-256` 校驗。

### 新增桌面殼層與 Windows 10 / 11 專屬整合 (`src-tauri`)
- 自動偵測 Windows OS Build Number：`Build >= 22000` 啟用 Windows 11 原生 **Mica** 雲母材質；`Build < 22000` 自動切換 Windows 10 純色 Fluent 介面避免視窗拖曳掉幀。
- 整合 Windows 工作列圖示進度條（`ITaskbarList3`）、系統匣常駐選單、單一實例鎖定、登錄檔系統 Proxy 讀取、NSIS 繁體中文安裝包與 Win10 WebView2 自動靜默安裝設定。

### 新增雙模式前端介面 (`src/`)
- **基本卡片模式**（`BasicCardListView.tsx`）與 **進階 IDM 高密度可調欄寬排序表格模式**（`ProDataTableView.tsx`）一鍵切換。
- **進階即時監控器**（`TaskInspectorPanel.tsx`，支援底部抽屜與獨立浮動視窗）：`<canvas>` 240 格位元組區塊地圖、60 秒吞吐量折線圖、`#1～#64` 線程即時連線表、HTTP 交握防封鎖日誌與不斷線動態調校滑桿。

### 新增瀏覽器自動接管擴充功能 (`browser-extension` & `fluxget-daemon`)
- Chrome / Microsoft Edge Manifest V3 擴充功能：自動攔截大檔案與常見封裝格式下載，攜帶 `Cookie`、`Referer`、`User-Agent` 移交 FluxGet，並附帶 `fluxget-native-host` 原生喚醒程式。
