# FluxGet 極流下載器 — 開發變更紀錄 (CHANGELOG)

## [v1.0.0] - 2026-12-02（雙層下載穩速引擎 ＋ Sequoia Kinetic Glass 動感介面 ＋ 四款配色佈景切換）

### 核心引擎：雙層下載速率穩定與平滑 Telemetry (`crates/fluxget-core/`)
- **非同步雙緩衝磁碟寫入 (`disk.rs`)**：`BufferedSegmentWriter` 改用雙緩衝（`pending_flush`）非同步寫碟架構，寫入磁碟與網路串流並行推進，徹底消除每寫滿 1 MB 產生的串流停頓鋸齒。
- **微步節流配速 (`limiter.rs`)**：收斂 `TokenBucketLimiter` 突發配額（`0.12s`）與單次最大睡眠粒度（`2ms–50ms`），限速模式下吞吐更為綿密平順。
- **滑動時間窗＋毛刺抑噪＋穩定 ETA (`coordinator.rs`, `models.rs`, `engine/telemetry.rs`)**：
  - 捨棄過度靈敏的單步短期指數權重，升級為可設定時間窗（**靈敏 1.5s / 平衡 3.0s 預設 / 超穩 5.0s**）＋ 突波異常值鉗位（Outlier Clamping）＋ 時間常數歸一化雙階 EWMA 與微抖動死區過濾。
  - ETA 計算改採獨立 5 秒長窗穩態速率，顯著減少剩餘時間秒數跳動。
  - Telemetry 快照同步輸出 `global_speed_history`（60 秒全域吞吐軌跡）與 `active_segment_speeds`（支援 16 條執行緒活力條）。

### 前端介面：Sequoia Kinetic Glass 動感體驗與 4 款佈景切換 (`src/`, `.stitch/`)
- **四款色系即時切換 (`ThemePickerPopover.tsx`, `GeneralSettingsSection.tsx`, `src/index.css`)**：整合 **太空灰深色**、**冰川銀淺色**，以及 Stitch **01 海鹽焦糖拿鐵**（`latte`）與 **03 深焙黑糖焙茶**（`mocha`）四種完整配色，可自頂部工具列調色盤選單或設定面板一鍵切換並同步持久化。
- **可收合動感速率橫幅 (`TelemetryRibbon.tsx`, `ThreadActivityBars.tsx`, `waveformCanvas.ts`)**：任務清單頂部新增可收合三區遙測橫幅，包含滾動平滑總速讀數（`RollingSpeedValue`）、平滑貝茲極光波形與發光脈衝端點，以及 16 條即時活躍執行緒活力光柱。
- **波浪流光進度條與檢視器強化 (`KineticProgressBar.tsx`, `SpeedChartCanvas.tsx`, `SegmentMapCanvas.tsx`)**：卡片與 Pro 表格皆採用與奶茶設計稿一致的雙層波浪動畫漸層進度條，並支援設定「速率平滑度」與「動態特效強度（完整／柔和／精簡省電）」。
- **全專案版本升版 (`1.0.0`)**：同步更新 `package.json`、`src-tauri`、`crates/fluxget-core`、`crates/fluxget-daemon`、`browser-extension/manifest.json`、設定更新檢查與介面版號。

## [v0.9.0] - 2026-12-01（Stitch Sequoia Glass 磨砂玻璃介面重設計 ＋ 統一雲端總管大整併與獨立視窗）

### 設計系統與 UI 重構 (`src/`, `.stitch/`)
- **Stitch `FluxGet Sequoia Glass` 設計系統匯入與升級 (`.stitch/DESIGN.md`, `src/index.css`)**：整合蘋果 macOS Sequoia 磨砂玻璃材質（`backdrop-filter` 毛玻璃層次、高光髮絲邊線、太空灰深色與冰川銀淺色雙主題 Token 校準），保留完整桌面工作站排版與膠囊式互動回饋。
- **浮動內嵌側邊欄與工具整合 (`src/components/layout/Sidebar.tsx`)**：將品牌標頭（`v0.9.0` 與 Rust 核心即時狀態燈）與防封鎖引擎併發使用率指標整合至獨立浮動側邊欄；新增可摺疊「自動分類資料夾」與「整合工具與雲端」分組，收斂原頂部 `BT 磁力引擎`、`雲端總管`（整合原 Google Drive / WebDAV NAS）、`雲端監看`、`Model Hub`、`遠端 / MCP` 與 `頻寬統計` 入口並保留即時徽章提示。
- **單列 Spotlight 頂部工具列 (`src/components/layout/TopHeader.tsx`, `src/App.tsx`)**：精簡頂部操作區為單一水平工具列，中央內嵌支援快捷搜尋與 `⌘K` 全域指令盤晶片的 Spotlight 搜尋膠囊，右側維持全域速錶／限速選單、「卡片 / 表格」分段切換及精簡系統按鈕；次工具列保留全選、重試失敗、動態浮動批次操作膠囊、批次匯入與完成後動作。
- **任務卡片、檢視器與玻璃工作表強化 (`BasicCardListView.tsx`, `TaskInspectorPanel.tsx`, `AddTaskModal.tsx`)**：依任務狀態與 BT 類型呈現語意化圖示色調、蘋果電光藍膠囊分頁檢視器，並升級「新增下載任務」為 macOS 磨砂玻璃工作表與四分頁分段切換。
- **統一雲端總管大整併與排版修復 (`CloudExplorerModal.tsx`, `CloudUploadTab.tsx`, `CloudAccountsTab.tsx`, `RemoteSortSearchBar.tsx`, `src-tauri/`)**：
  - 將原本重複的 `WebDavModal`、`GoogleDriveModal` 整併進單一 4 分頁「統一雲端總管」（`檔案瀏覽`｜`上傳至此目錄`｜`雲端對雲端串流`｜`空間與帳號管理`），並精簡側邊欄只保留單一「雲端總管」入口。
  - 新增視窗全螢幕最大化切換、左側「所有已掛載空間」拖拉調寬（記憶寬度）、一鍵收合與雙行文字換行，徹底解決長空間名稱吃字問題。
  - 新增 Tauri 獨立桌面視窗命令 `open_cloud_explorer_window`，支援一鍵彈出成可自由拖曳／縮放的獨立視窗（與主視窗平行操作）。
  - 重構 `RemoteSortSearchBar` 為雙列防重疊排版，徹底修正「僅目前目錄」與「名稱」排序下拉選單重疊的歷史問題。
- **全專案版本升版 (`0.9.0`)**：同步更新 `package.json`、`src-tauri`、`crates/fluxget-core`、`crates/fluxget-daemon`、`browser-extension/manifest.json` 與介面版本顯示。

## [v0.8.0] - 2026-12-01（雲端自動監看 ＋ Telegram / 區網 QR 手機遙控 ＋ 內建 MCP Server ＋ 跨機端對端加密同步）

### 核心引擎：雲端追更、遠端遙控與端對端加密同步 (`crates/fluxget-core/`)
- **#05 雲端自動監看資料夾 (`cloud_watch.rs`, `storage.rs`)**：新增 `cloud_watch_rules` 與 `cloud_watch_seen` SQLite 資料表，支援依設定間隔定期掃描 Google Drive（含多帳號 `profileId`）或 WebDAV 目錄，比對 `modifiedTime`/`ETag` 並套用 `includeGlobs` / `excludeGlobs` 過濾後自動加入不重複之下載任務，亦支援手動觸發同步報告。
- **#17 Telegram Bot 與區網手機 Web 遙控 (`remote_control.rs`, `bridge.rs`)**：
  - **Telegram Bot 長輪詢**：Bot Token 以 DPAPI 加密保護，強制驗證非空白 `allowed_chat_ids` 白名單並記錄未授權攔截次數，支援 `/list`、`/add <url>`、`/pause`、`/resume`、`/status` 及完成推播通知。
  - **隔離式區網行動端遙控**：本機擴充橋接維持僅監聽 `127.0.0.1`；區網遙控採用獨立可選 `0.0.0.0` TCP 監聽與 `ring::rand::SystemRandom` 配對金鑰（24 小時效期與 `constant_time::verify_slices_are_equal` 常數時間校驗），提供手機瀏覽器操作介面。
- **#19 跨機加密設定與佇列同步 (`cloud_sync_snapshot.rs`)**：使用 `ring` (`PBKDF2-HMAC-SHA256` 100,000 次迭代 + `AES-256-GCM` 隨機 12B Nonce) 加密可攜式設定與佇列快照至 Google Drive `appDataFolder` 或 WebDAV；密碼僅存於記憶體不落地，並自動剝離本機絕對路徑與明文憑證。
- **#16 本地橋接路由擴充 (`bridge.rs`)**：擴充 `POST /api/v1/remote/browse`（含 `/api/v1/cloud/search` 別名）、`GET /api/v1/cloud-watch` 與 `POST /api/v1/cloud-watch/sync` 供 MCP Server 呼叫。

### Tauri IPC、內建 MCP Server 與可攜版封裝修正 (`src-tauri/`, `crates/fluxget-daemon/`, `scripts/`, `.github/`)
- **#16 內建 MCP Server (`crates/fluxget-daemon/`)**：新增 `--mcp` stdio JSON-RPC 2.0 MCP Server 模式，暴露 `fluxget_list_tasks`、`fluxget_add_download`、`fluxget_pause_task`、`fluxget_resume_task`、`fluxget_cloud_search`、`fluxget_model_hub_inspect` 與 `fluxget_cloud_watch_sync` 工具，並新增 `mcp_get_client_config_cmd` 提供 Antigravity / Claude Desktop / Cursor 一鍵設定 JSON。
- **IPC 與封裝腳本升級**：於 `src-tauri/src/{commands,lib}.rs` 註冊全部 16 項 v0.8.0 指令；修正 `scripts/build-windows-installer.bat` 與 `.github/workflows/release-windows.yml` 於 Portable 封裝階段複製 `WebView2Loader.dll`（若存在）；將 `src-tauri`、`fluxget-daemon` 與 `browser-extension` 版號升至 `0.8.0`。

### 前端介面：雲端監看、QR 掃碼遙控、MCP 設定與跨機加密同步 (`src/`)
- **#05 雲端監看視窗 (`CloudWatchModal.tsx`)**：提供 Google Drive / WebDAV 監看規則 CRUD、Glob 過濾、輪詢間隔與遞迴設定、啟用開關及「立即同步」掃描報告顯示。
- **#17/#16 遠端遙控與 MCP 中心 (`RemoteControlModal.tsx`, `src/utils/qrCode.ts`)**：整合零外部相依之純 TypeScript ISO/IEC 18004 QR Code SVG 產生器（含配對 Token 輪替與網址複製）、Telegram Bot Token/白名單設定與連線測試，以及 MCP Client JSON 一鍵複製面板。
- **#19 跨機加密同步 (`CloudSyncSnapshotSection.tsx`, `SettingsModal.tsx`)**：於設定「雲端同步、規則與備份」分頁新增加密快照目標設定（`gdrive_appdata` / `webdav`）、不落地密碼輸入及 Push/Pull 還原統計顯示。
- **入口與版號更新 (`TopHeader.tsx`, `App.tsx`, `CommandPaletteModal.tsx`, `ExtensionGuideModal.tsx`, `UpdaterSection.tsx`, `package.json`)**：新增頂部工具列與 `Ctrl+K` 指令盤捷徑並將版號升至 `0.8.0`（完整保留 Apple macOS 與 Windows 11 Fluent 雙風格）。

## [v0.7.0] - 2026-12-01（分流代理與 DoH ＋ 多鏡像協同加速 ＋ BYOK AI 網路醫生與 Ctrl+K 指令列 ＋ Model Hub 通道）

### 核心引擎：分流代理與 DoH、多鏡像協同加速、BYOK AI 助理與 Model Hub (`crates/fluxget-core/`)
- **#08 分流代理路由與 DoH 加密解析 (`network_routing.rs`, `probe.rs`)**：支援依任務覆寫（`proxyOverride`）或依網域 `ProxyRule` 自動切換 `direct` / `system` / `http` / `https` / `socks5` / `socks5h`（內建純 Tokio RFC 1928 本地 CONNECT 橋接，零額外外部依賴）與客戶端連線池快取；新增純 `reqwest` `DohResolver` 支援 Cloudflare `1.1.1.1`、Google `8.8.8.8` 與自訂 DoH 端點。
- **#09 多鏡像協同下載與可選 HTTP/3 閘控 (`coordinator.rs`, `probe.rs`, `Cargo.toml`)**：支援多鏡像來源之大小與強 `ETag` 一致性校驗、分段輪詢竊取與慢速／失敗鏡像自動冷卻退避回主站續傳；`http3 = ["reqwest/http3"]` 預設關閉以確保 Windows 編譯相容性並回報 `http3Supported` 能力旗標。
- **#14/#15 BYOK AI 網路醫生、安全指令解析與智慧檔名清洗 (`ai_assistant.rs`, `storage.rs`)**：新增 DPAPI 加密保護之 `ai_providers` 供應商保險箱（OpenAI / Gemini / Claude / Ollama / Custom）、請求前隱私脫敏器（遮蔽 Cookie / Authorization / Bearer / JWT / 敏感查詢參數）、嚴格白名單之結構化修復套用與 `Ctrl+K` 指令解析，以及無 Key 時的本機啟發式診斷與檔名清洗。
- **#18 GitHub Releases 與 HuggingFace Model Hub (`model_hub.rs`, `bridge.rs`)**：自動解析 GitHub Releases（含 `SHA256SUMS.txt` / 摘要雜湊）與 HuggingFace 倉儲檔案樹（含 `lfs.oid` SHA-256 與量化標籤如 `Q4_K_M`），支援一鍵批次入列校驗與瀏覽器橋接路由，並將 `fluxget-core` 升版至 `0.7.0`。

### Tauri IPC、Model Hub 瀏覽器接力與擴充升版 (`src-tauri/`, `crates/fluxget-daemon/`, `browser-extension/`)
- **IPC 與可選 `http3` 閘控**：於 `src-tauri/src/{commands,lib}.rs` 註冊全部 12 項 v0.7.0 指令，新增可選 `http3` feature（預設關閉），並串接 `fluxget://model-hub?url=...` 與 `fluxget://model-hub-handoff` 主視窗喚醒接力。
- **瀏覽器擴充功能與 Native Host**：支援 HuggingFace 倉儲與 GitHub Releases 頁面偵測，新增「🤖 送入 FluxGet Model Hub」懸浮選單、Popup 與右鍵選單，並將 `src-tauri`、`fluxget-daemon` 與 `browser-extension` 版號同步升版至 `0.7.0`。

### 前端介面：分流代理、多鏡像、AI 智慧助理與 Model Hub (`src/`)
- **#08/#09 代理路由、DoH、多鏡像與 HTTP/3 介面 (`DirectDownloadTab.tsx`, `NetworkConnectionsSection.tsx`)**：支援單任務 `proxyOverride`、多鏡像網址編輯與一致性探測、網域 `proxyRules` 管理、`Cloudflare` / `Google` / 自訂 DoH DNS 測試，以及依編譯能力顯示之 `preferHttp3` 開關。
- **#14/#15 AI 網路醫生、智能檔名與 `Ctrl+K` 全域指令列 (`AiSettingsSection.tsx`, `AiDoctorModal.tsx`, `CommandPaletteModal.tsx`)**：支援 BYOK AI 供應商設定與隱私脫敏預覽、失敗任務一鍵診斷與修復建議套用、智慧檔名清洗預覽，以及 `Ctrl+K` / `Cmd+K` 自然語言指令列。
- **#18 Model Hub 介面 (`ModelHubModal.tsx`, `TopHeader.tsx`, `AddTaskModal.tsx`)**：整合 HuggingFace 與 GitHub Releases 權重／版本資產清單、量化標籤與 SHA-256 預覽及一鍵批次入列，並將 `package.json` 與介面版號升至 `0.7.0`。

## [v0.6.0] - 2026-11-30（多帳號雲端總管 ＋ 跨雲無落地串流直傳 ＋ WinRT 互動通知與遊戲勿擾 ＋ 安全掃描與壓縮包預檢）

### 核心引擎強化：多帳號 Google Drive、跨雲串流、遊戲勿擾、安全掃描與壓縮包預檢 (`crates/fluxget-core/`)
- **#02 多帳號 Google Drive 與統一目標列舉 (`storage.rs`, `gdrive.rs`, `engine/`)**：新增 DPAPI 加密保護之 `gdrive_accounts` 資料表與 v0.5 `gdrive_session.json` 自動遷移，支援多組 Google 帳號即時切換、移除與 `accountId` 隔離瀏覽／上下傳。
- **#03 跨雲無落地串流直傳引擎 (`cloud_transfer.rs`, `webdav.rs`)**：透過有界 `mpsc(16)` 記憶體管道串接 `gdrive` / `webdav` / `http` 來源至 `gdrive` Resumable Upload 或 `webdav` PUT，全程零本機 SSD 暫存並支援即時進度廣播與取消。
- **#11 全螢幕／遊戲勿擾偵測 (`platform.rs`, `engine/telemetry.rs`)**：透過 Win32 `SHQueryUserNotificationState` 自動偵測全螢幕遊戲／簡報狀態，自動靜音通知並依設定比例暫時節流下載頻寬。
- **#12 Windows Defender 掃毒與 MOTW 安全標記 (`platform.rs`, `engine/task_lifecycle.rs`)**：下載完成自動寫入 `:Zone.Identifier` NTFS ADS，並針對執行檔／壓縮包／腳本觸發 `MpCmdRun.exe -Scan -ScanType 3` 安全掃描（支援手動重掃）。
- **#13 壓縮包內容預覽與偽裝警訊 (`archive_preview.rs`)**：支援下載前透過 HTTP `Range` 讀取遠端 ZIP EOCD／Zip64 中央目錄，以及下載後預覽 `.zip` / `.tar` / `.tar.gz` / `.7z` 內部樹狀結構，自動偵測雙副檔名偽裝、路徑穿越、絕對路徑、RLO 控制字元與加密項目，並將 `fluxget-core` 升版至 `0.6.0`。

### Windows 原生互動式通知、URI 協定與擴充升版 (`src-tauri/src/{toast,commands,lib}.rs`, `browser-extension/`)
- **#11 Windows 原生互動式 Toast 通知**：任務完成時透過 WinRT `ToastNotificationManager` 彈出含「開啟檔案」與「開啟資料夾」按鈕的原生通知，並於 HKCU 註冊 `fluxget://` 協定處理單實例與冷啟動回呼，自動遵循全域與全螢幕勿擾狀態。
- **桌面殼層與擴充版號升版**：將 `src-tauri`、`fluxget-daemon` 與 `browser-extension` 版號同步升版至 `0.6.0`，並支援多帳號標示。

### 統一雲端總管、跨雲直傳與壓縮包預檢介面 (`src/`)
- **#02 統一雲端總管與多帳號切換 (`CloudExplorerModal.tsx`, `GoogleDriveModal.tsx`)**：整合 Google Drive 多帳號切換／新增／移除、WebDAV、SMB 與本機指定空間於單一介面，並串接排序搜尋與 Google Docs 匯出。
- **#03 跨雲無落地串流直傳介面 (`CloudExplorerModal.tsx`)**：提供免經本機 SSD 暫存之雲端對雲端直傳面板，即時顯示位元組進度、傳輸速度與取消控制。
- **#13 壓縮包內容與安全預檢彈窗 (`ArchivePreviewModal.tsx`, `DirectDownloadTab.tsx`)**：支援下載前 HTTP Range EOCD 遠端 `.zip` 預檢與下載後本地壓縮包樹狀瀏覽，高風險雙副檔名偽裝／路徑穿越／RLO 字元即時警示。
- **#11/#12 勿擾與安全徽章 (`GeneralSettingsSection.tsx`, `BasicCardListView.tsx`, `ProDataTableView.tsx`, `TaskContextMenu.tsx`, `TopHeader.tsx`)**：新增全螢幕遊戲自動勿擾降速比例、互動式 Toast、Windows Defender 掃描與 MOTW 標記開關與狀態徽章，並將前端版號升至 `0.6.0`。

## [v0.5.0] - 2026-11-30（雲端與指定空間排序搜尋 ＋ 核心穩定性強化 ＋ 架構重構與雙軌更新器）

### 雲端硬碟與指定空間排序與精準搜尋 (#01, #04) (`crates/fluxget-core/src/remote_browse.rs`, `gdrive.rs`, `webdav.rs`, `storage.rs`)
- **統一遠端與本地瀏覽引擎 (`remote_browse.rs`)**：支援 Google Drive、WebDAV、本機與 SMB 空間之統一排序（`name` / `modifiedTime` / `size` / `ext`，支援升降冪與資料夾優先）與精準篩選（`contains` / `exact` / `wildcard` / `regex`、副檔名群組過濾、檔案大小與修改時間區間）。
- **Google Drive 進階支援 (`gdrive.rs`)**：新增動態 `orderBy`、`nextPageToken` 分頁載入、有界並發遞迴搜尋（`Semaphore(4)`）、Google Docs/Sheets/Slides/Drawings 多格式匯出下載（`.pdf` / `.docx` / `.xlsx` / `.pptx` / `.csv` / `.txt` / `.png` / `.svg`），以及完成後自動依 `expected_hash`（`sha256` / `md5`）驗證檔案完整性。
- **WebDAV 時間解析與有界遞迴 (`webdav.rs`)**：新增 `parse_webdav_date_ms` 統一轉換 RFC 1123 / RFC 850 / asctime / ISO 8601 至 `modifiedEpochMs`，並支援帶深度與筆數上限及迴圈防護的並發遞迴 `PROPFIND`。
- **SQLite 索引快取 (`storage.rs`)**：新增 `remote_index_cache` 資料表（5 分鐘 TTL 與異動失效機制）加速雲端目錄切換。

### 核心穩定性、防休眠與自動解析強化 (#06, #07, #10) (`crates/fluxget-core/src/{platform,coordinator,curl_parser,storage,engine/}.rs`)
- **#06 `WakeLockGuard` 與斷網恢復自動續傳**：導入 RAII 防休眠守衛並於斷網中斷後標記 `networkInterrupted`，背景每 5 秒偵測連線恢復即自動續傳。
- **#07 慢速尾段剔除與競速接手 (`coordinator.rs`)**：尾段剩餘 `< 16 MB` 且連續 3 秒低於平均速度 15% 時，透過子 `CancellationToken` 安全刷寫釋放後由新連線零重複位元組接手。
- **#10 網站設定檔 (Site Profiles) 與純 Rust cURL / PowerShell 解析器**：新增 DPAPI 加密保護的 `site_profiles` 資料表與網域自動匹配合併請求標頭；新增無 Shell 執行的純 Rust 詞法解析器 `curl_parser.rs` 支援 POSIX/cmd `curl` 與 PowerShell `Invoke-WebRequest` / `iwr` / `irm`。

### 核心引擎重構與雙軌自動更新器 (#20)
- **核心模組化 (`crates/fluxget-core/src/engine/`)**：將 3,034 行 `engine.rs` 拆分為 `mod.rs`、`task_lifecycle.rs`、`http_runner.rs`、`cloud_sync.rs` 與 `telemetry.rs`，並將 `fluxget-core` 升版至 `0.5.0`。
- **雙軌自動更新器與封裝流程升級 (`src-tauri/src/updater.rs`, `.github/workflows/`, `scripts/`)**：
  - **安裝版與可攜版雙軌偵測**：支援 NSIS/MSI 安裝版與 Portable `.zip` 可攜版自動識別及對應更新資產拉取（支援 `stable` / `beta` 更新頻道）。
  - **64 線程高速更新與 SHA-256 校驗**：透過內建 `DownloadEngine` 以最高 64 線程拉取更新包並進行 `SHA-256` 完整性驗證；Portable 模式透過原子 PowerShell 置換腳本（含 `.bak` 回滾機制）保留 SQLite 任務庫與雲端憑證。
  - **Release 產物擴充**：CI 與建置腳本新增產出 `FluxGet-Windows-x64-portable.zip` 與 `SHA256SUMS.txt`。

### 瀏覽器擴充功能模組化與版本統一 (`browser-extension/`)
- 將 `content.js` 拆分為 `sniffer.js`（串流嗅探與平台識別）、`floating_ui.js`（Shadow DOM 浮動下載選單與目標資料夾樹瀏覽器）與 `content.js`（生命週期接線），並將擴充功能與桌面殼層版號同步升版至 `0.5.0`。

### 前端介面重構、雲端搜尋列與設定中心升級 (`src/`)
- **共用遠端瀏覽與排序搜尋元件 (`src/hooks/useRemoteBrowser.ts`, `src/components/common/RemoteSortSearchBar.tsx`)**：整合至 `GoogleDriveModal`、`WebDavModal` 與 `CloudFolderPicker`，提供名稱 / 修改時間 / 大小 / 副檔名排序、資料夾優先切換、`contains` / `exact` / `wildcard` / `regex` 精準搜尋、目前目錄 / 遞迴 / 全域範圍切換、副檔名群組膠囊、大小與日期篩選、分頁載入（載入更多 / 全部載入）及 Google Docs 多格式匯出選擇器。
- **大型彈窗模組化重構 (`src/components/modals/add-task/`, `src/components/modals/settings/`)**：
  - 將 `AddTaskModal.tsx` 拆分為 6 個子模組，支援貼上 `curl` / PowerShell `Invoke-WebRequest` 自動詞法拆解網址、Header 與 Cookie，並支援統一 `expectedHash`。
  - 將 `SettingsModal.tsx` 拆分為 6 個設定分區，完整保留 Apple macOS 與 Windows 11 Fluent 雙風格，新增 Site Profiles CRUD 管理、防休眠鎖定 / 慢速尾段剔除 / 斷網自動續傳開關，以及支援 `stable` / `beta` 頻道與安裝版 / 可攜版即時進度的更新器面板。
- **前端版號升版**：`package.json` 與頂欄／擴充引導文字同步更新至 `v0.5.0`。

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
