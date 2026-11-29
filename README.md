<div align="center">

# ⚡ FluxGet 極流下載器

**專為 Windows 11（原生 Mica 雲母材質）與 Windows 10（1809+）打造的高速多線程、BT 磁力與雲端自動化下載管理中樞**

[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20(x64)-0078D4?style=for-the-badge&logo=windows)](https://github.com/he46571-pixel/FluxGet/releases)
[![Core](https://img.shields.io/badge/Engine-Rust%20%2B%20Tauri%20v2-orange?style=for-the-badge&logo=rust)](https://www.rust-lang.org/)
[![Frontend](https://img.shields.io/badge/UI-React%2019%20%2B%20TypeScript-61DAFB?style=for-the-badge&logo=react)](https://react.dev/)
[![Release](https://img.shields.io/github/v/release/he46571-pixel/FluxGet?style=for-the-badge&color=30d158)](https://github.com/he46571-pixel/FluxGet/releases)
[![License](https://img.shields.io/badge/License-MIT-blue?style=for-the-badge)](./Cargo.toml)

[📥 前往 Releases 下載免安裝版](https://github.com/he46571-pixel/FluxGet/releases) · [🧩 瀏覽器擴充安裝教學](#-瀏覽器自動接管與懸浮選單browser-extension) · [🛠️ 本機編譯與測試](#-在-windows-10--11-本機編譯與測試)

</div>

---

## 📖 專案簡介

**FluxGet 極流下載器** 是一款以 **Rust** 核心引擎驅動、搭配 **Tauri v2 + React 19 + TypeScript** 建構的新世代桌面下載器。它不僅具備傳統 IDM 級別的 HTTP 多線程分段與動態工作竊取技術，更原生整合 **BitTorrent / 磁力連結（`librqbit`）**、**影音串流嗅探解析（`yt-dlp` / `ffmpeg`）** 以及 **Google Drive / Rclone / WebDAV / SMB 跨空間雙向傳輸與自動備份**，讓「下載 → 分類 → 轉存雲端」一氣呵成。

---

## ✨ 核心技術與功能詳解

### 1. 🚀 `1 ～ 64` 線程動態工作竊取引擎（Dynamic Work-Stealing）
- **HTTP Range 併發分段**：完整支援 `206 Partial Content` 多線程並行下載。
- **無縫動態竊取（Zero-Waste Stealing）**：當高頻寬線程提前完成自身區塊時，透過 `AtomicU64` 原子操作即時截斷慢速線程的終點偏移並對半切分支援，**零斷線重連開銷、零位元組浪費**。
- **智慧線程配額**：依據檔案大小自動分配最適線程數，亦可針對單一任務強制鎖定高併發。

### 2. 💾 Windows NTFS 稀疏檔案「零合併」落盤（Zero-Merge Sparse I/O）
- 呼叫 Win32 `DeviceIoControl(FSCTL_SET_SPARSE)` 預先配置 `.fluxpart` 稀疏檔案。
- 搭配每線程獨立 `256 KB` 緩衝區與 `FileExt::seek_write` 無鎖隨機偏移寫入，下載達 100% 瞬間原子重新命名為正式檔名。
- **徹底消除傳統下載器在大檔案「99% 合併階段卡死硬碟」的痛點**。

### 3. 🛡️ 四道防伺服器封鎖保護（Anti-Ban Protection）
| 防護機制 | 運作原理 |
| :--- | :--- |
| **階梯式平滑升檔** | `1 → 4 → 8 → 16 → 32 → 64` 漸進式擴增連線，避免瞬間高併發觸發 WAF / Cloudflare CC 防護。 |
| **異常自動煞車降檔** | 偵測到 `HTTP 429 / 503` 時立即將併發上限折半降檔並執行指數退避，保護家用 IP 不被封鎖。 |
| **單網域總連線池鎖定** | 透過全域 `HostPool` 跨任務控管同一網域的總連線數，避免塞爆路由器 NAT 表。 |
| **安全續傳與雜湊校驗** | SQLite WAL 模式每 500ms 持久化斷點偏移，續傳時比對 `If-Range: <ETag>` 防止檔案損毀，完成後自動計算 `SHA-256` 雜湊。 |

### 4. 🧲 內建 BitTorrent / 磁力連結引擎（`librqbit`）
- 支援 `magnet:` 磁力連結、`.torrent` 種子檔拖放與 Windows `.torrent` 檔案關聯雙擊開啟。
- 支援單檔勾選下載、即時 Peers 連線數、上下行速率監控與做種分享率顯示。

### 5. ☁️ 多空間雲端直連與「即點即選」自動化備份
- **支援空間**：
  - **Google Drive**：支援 **Rclone 免設定一鍵 OAuth 登入**（自動開啟「我的雲端硬碟」與「與我共用」雙 WebDAV 通道）及 **自訂 Google Cloud API**。
  - **WebDAV / NAS**：完整相容 Synology、QNAP、OpenList / AList 等標準 WebDAV 伺服器。
  - **SMB 網路芳鄰**：支援 `\\NAS\Share` UNC 路徑與本機磁碟機直連複製。
- **內嵌資料夾瀏覽器**：於「新增任務」、「全域設定」及「網頁懸浮選單」中選取雲端空間時，自動列舉遠端現有資料夾，可直接點擊進入、回上一層或即時新建子資料夾。
- **左側「上傳紀錄」頁籤**：統一收錄手動拖放/選取上傳與下載後自動備份上傳紀錄，寫入 SQLite 持久化保存，重開軟體仍可檢視並支援失敗一鍵重試。

### 6. 🎨 雙模式主視窗 ＋ 精簡懸浮小視窗（Mini Mode）
- **雙檢視模式**：一鍵切換 **macOS / Fluent 卡片檢視** 與 **IDM 風格多欄表格檢視**（支援欄位寬度拖曳與底部/獨立視窗即時監控器）。
- **精簡小視窗（Mini Mode）**：支援拖曳網址加入下載，同步即時顯示 **HTTP 下載 + BT 磁力 + 雲端上傳進度**，並提供「全部 / 下載 / 上傳 / 已完成」快速篩選。

---

## 🧩 瀏覽器自動接管與懸浮選單（`browser-extension/`）

內附 Chrome / Microsoft Edge **Manifest V3** 擴充功能：
1. **智慧攔截接管**：自動攔截大檔案下載（包含透過 `onDeterminingFilename` 還原 Google Drive 等間接載點的真實檔名與副檔名），連同登入 `Cookie`、`Referer`、`User-Agent` 移交 FluxGet，並支援 Native Messaging 自動喚醒主程式。
2. **網頁懸浮下載按鈕**：於影片網站或載點頁面自動顯示懸浮面板，可一鍵解析 4K/1080p/MP3 串流，或直接選擇雲端資料夾「下載並自動上傳備份」。

### 載入方式
1. 開啟 Chrome (`chrome://extensions`) 或 Edge (`edge://extensions`)。
2. 開啟右上角 **「開發人員模式」**。
3. 點擊 **「載入解壓縮的擴充功能」**，選擇專案內的 `browser-extension/` 資料夾即可。

---

## 🗂️ 專案架構

```text
FluxGet-Source-Updatable/
├── crates/
│   ├── fluxget-core/        # Rust 核心下載引擎、BT 管理、WebDAV/GDrive/SMB、SQLite 持久化
│   └── fluxget-daemon/      # 背景服務與瀏覽器 Native Messaging 橋接器 (fluxget-native-host)
├── src-tauri/               # Tauri v2 桌面應用程式主殼、視窗管理與 IPC 指令註冊
├── src/                     # React 19 + TypeScript + Zustand 前端介面
│   ├── components/views/    # 卡片檢視、IDM 表格檢視、小視窗、上傳紀錄檢視
│   ├── components/modals/   # 新增任務、雲端中樞、BT 管理、全域設定視窗
│   └── components/common/   # 內嵌雲端資料夾選擇器、右鍵選單等共用元件
├── browser-extension/       # Chrome / Edge Manifest V3 自動接管與影音嗅探擴充功能
└── scripts/                 # Windows 一鍵編譯與封裝腳本
```

---

## 🛠️ 在 Windows 10 / 11 本機編譯與測試

### 環境需求
- **Rust Stable**（`x86_64-pc-windows-msvc` 或 `x86_64-pc-windows-gnu`）
- **Node.js 22+** 與 npm

### 驗證與打包指令
```powershell
# 1. 安裝前端相依套件與執行靜態檢查 / 編譯
npm install
npx oxlint src browser-extension
npm run build

# 2. 執行 Rust 核心引擎單元測試
cargo test -p fluxget-core

# 3. 編譯瀏覽器 Native Messaging 橋接器
cargo build --release -p fluxget-daemon --bin fluxget-native-host

# 4. 啟動開發模式 或 打包正式版 Windows 執行檔 / 安裝包
npx tauri dev
npx tauri build              # 產出 NSIS / MSI 安裝包
npx tauri build --no-bundle  # 僅產出免安裝版 FluxGet.exe
```

---

## 🔒 隱私與本機資料安全

- 所有個人設定、下載／上傳歷史資料庫（`fluxget.sqlite3`）、WebDAV / SMB 連線帳密（經 **Windows DPAPI** 綁定目前系統使用者加密）與 Rclone / Google Drive 授權皆獨立儲存於 **`%LOCALAPPDATA%\FluxGet`**。
- 編譯出的可攜式程式資料夾本身**不包含任何個人隱私或帳號資料**，可安全複製至其他電腦或分享使用。

---

## ⚖️ 免責聲明 / Legal Disclaimer

> **[繁體中文]**
>
> 本軟體（FluxGet 極流下載器）為個人開源專案，**僅供技術交流與學習用途**。
>
> - 本軟體設計上支援下載使用者**個人合法擁有版權、Creative Commons（CC）授權、或經原始發布者明確公開授權**之檔案；**不得**用於下載、散佈或儲存受著作權保護且未經授權之內容。
> - 使用者須自行遵守**所在地法律法規**（包含但不限於著作權法、電腦處理個人資料保護法）及各目標網站之**服務條款（Terms of Service）**，因使用本軟體所產生之任何法律責任，概由使用者自行承擔，開發者不負任何連帶責任。
> - 本軟體以「**現狀（AS IS）**」提供，不對下載速度、成功率、資料完整性或任何特定用途之適用性作出保證；因使用本軟體造成之任何直接或間接損失，開發者概不負責。
> - 本專案與 Google、Microsoft、Cloudflare、及任何第三方雲端服務供應商**無從屬、贊助或合作關係**；相關商標歸各原廠所有。

---

> **[English Summary]**
>
> FluxGet is an open-source personal project provided for **educational and technical reference purposes only**.
>
> - This software is intended solely for downloading files that you **legally own, hold a valid license for, or that are explicitly released under a permissive license** (e.g., Creative Commons, public domain). It must **not** be used to download, copy, or distribute copyright-protected material without authorization.
> - You are solely responsible for complying with **all applicable local laws and regulations** (including but not limited to copyright law and data protection regulations) and the **Terms of Service** of any website you access. The developer assumes **no liability** for any legal consequences arising from your use of this software.
> - This software is provided **"AS IS"** without warranty of any kind, express or implied. The developer shall not be liable for any direct or indirect damages resulting from the use or inability to use this software.
> - This project is **not affiliated with, endorsed by, or sponsored by** Google, Microsoft, Cloudflare, or any other third-party service provider. All trademarks belong to their respective owners.

---

*最後更新 Last Updated：2026-11-29*
