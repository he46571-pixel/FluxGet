# FluxGet（極流下載器）— 完整系統設計規劃、開發紀錄與未來更新總手冊

* **軟體名稱**：FluxGet 極流下載器（`com.fluxget.app`｜暫存檔副檔名：`.fluxpart`）
* **當前版本**：`v0.1.0`
* **支援系統**：**Windows 11（原生 Mica 雲母材質整合）** 與 **Windows 10（1809+ 完整向下相容）**
* **核心技術棧**：Rust (`tokio` + `reqwest` + `rusqlite` + `windows-sys`) ＋ Tauri v2 ＋ React 19 + TypeScript + Zustand + TanStack Table

---

## 第一部分：已完成開發紀錄總覽（Changelog — 我們已經完成了哪些項目）

本專案已從零完成核心引擎、桌面端雙模式介面、Windows 10/11 系統整合與瀏覽器擴充功能的完整實作與自動化驗證：

### 1.1 已實作核心功能清單 (`v0.1.0`)
1. **`1 ～ 64` 線程動態工作竊取引擎（Dynamic Work-Stealing）**
   * 支援 HTTP `Range` (`206 Partial Content`) 多線程分段同時下載；若目標伺服器不支援分段，自動平滑退回單線程串流下載。
   * 實作 **`AtomicU64` 終點無縫截斷演算法**：當快速線程提早載完時，不需中斷慢速線程既有的 TCP/TLS 連線，直接將慢速線程的剩餘區間對半切分並派發新線程支援（對齊 4 KB 磁區邊界），達成零位元組浪費。
2. **四道防伺服器封鎖保護機制（Anti-Ban Protection）**
   * **階梯式平滑升檔（Gradual Ramp-up）**：以 `1 → 4 → 8 → 16 → 32 → 64` 每隔 `180ms` 平滑加開連線，避免瞬間併發觸發 Cloudflare / WAF 的 CC 攻擊封鎖。
   * **異常自動煞車降檔（Auto-Fallback）**：偵測到 `HTTP 429 Too Many Requests` 或 `503 Service Unavailable` 時，立即將有效併發上限折半降檔並執行指數退避重試（Exponential Backoff + Jitter），保護家用 IP。
   * **同網域總連線池鎖定（`HostPool`）**：跨任務控管同一來源網域的總活躍連線數（預設 24 條），避免多任務同時啟動塞爆家用分享器 NAT 表。
   * **依檔案大小智慧配額**：`< 2 MB` 自動單線程直連；大檔案自動拉滿設定線程，並保留「強制開滿線程」進階開關。
3. **Windows NTFS 稀疏檔案「零合併」直接落盤（Zero-Merge Sparse I/O）**
   * 透過 Win32 `DeviceIoControl(..., FSCTL_SET_SPARSE, ...)` 建立 `.fluxpart` 稀疏檔，搭配每線程獨立 `256 KB` 寫入緩衝區與無鎖隨機偏移寫入（Windows `FileExt::seek_write`），100% 完成瞬間原子重新命名，徹底消除傳統 IDM「99% 合併大檔案卡死硬碟」的痛點。
4. **SQLite WAL 斷點續傳與完整性校驗**
   * 採用 SQLite `WAL` 模式每 `500ms` 批次寫入各分段即時位元組偏移量；程式異常關閉或斷電重開後自動轉為安全暫停狀態，續傳時透過 `If-Range: <ETag>` 驗證遠端檔案一致性。
   * 下載完成後支援串流計算並驗證 `SHA-256` 雜湊值。
5. **雙模式桌面 UI ＋ IDM 風格可拆離進階監控器**
   * **基本模式（Fluent 卡片檢視）** 與 **進階模式（IDM 多欄位可調寬度、可排序專業表格）** 一鍵無縫切換。
   * **單任務進階即時監控器**（支援底部抽屜與雙擊彈出獨立浮動視窗）：內建 HTML5 `<canvas>` 240 格位元組區塊地圖、60 秒吞吐量曲線、`#1～#64` 逐線程狀態表、HTTP 交握防封鎖日誌，以及**下載中即時調整線程數／單任務限速滑桿**。
6. **Windows 11 / Windows 10 專屬整合與瀏覽器自動接管**
   * 自動偵測 Windows Build（`>= 22000` 啟用 Win11 Mica 雲母材質；`< 22000` 自動切換 Win10 流暢純色 Fluent 介面防視窗拖曳卡頓）、工作列圖示進度條（`ITaskbarList3`）、系統匣常駐、單一實例鎖定與讀取登錄檔系統 Proxy。
   * 完成 Chrome / Microsoft Edge **Manifest V3 自動接管擴充功能**（自動攔截下載並連同登入 `Cookie`、`Referer`、`User-Agent` 移交 FluxGet，附帶 `fluxget-native-host` 支援主程式未開時自動喚醒）。

### 1.2 全專案程式碼檔案職責索引表

| 路徑 | 模組職責說明 |
| :--- | :--- |
| `crates/fluxget-core/src/models.rs` | 全系統共用資料結構、任務狀態機、自動分類規則與檔案大小智慧線程配額邏輯 |
| `crates/fluxget-core/src/coordinator.rs` | 多線程協調器核心：階梯式升檔、`AtomicU64` 動態工作竊取、`429/503` 自動降檔與重試退避 |
| `crates/fluxget-core/src/disk.rs` | Windows NTFS `FSCTL_SET_SPARSE` 稀疏檔預配置、`256 KB` 緩衝寫入與串流 `SHA-256` 校驗 |
| `crates/fluxget-core/src/limiter.rs` | 雙層 Token Bucket 平滑限速器（全域＋單任務）與單網域連線池 `HostPool` |
| `crates/fluxget-core/src/probe.rs` | `GET bytes=0-0` 網址探測器、RFC 5987 UTF-8 檔名解碼、Windows 系統憑證與 Proxy 整合 |
| `crates/fluxget-core/src/storage.rs` | SQLite WAL 資料庫讀寫、分段進度 Checkpoint 與異常斷電自動恢復邏輯 |
| `crates/fluxget-core/src/platform.rs` | Windows 10/11 OS Build 偵測、登錄檔系統 Proxy 讀取與 Windows 非法字元／保留字過濾 |
| `crates/fluxget-core/src/engine.rs` | 多任務排程佇列管理、10Hz 遙測聚合器與對外控制介面 |
| `crates/fluxget-core/src/bridge.rs` | 本機 `127.0.0.1:17890` HTTP / WebSocket 橋接伺服器（供瀏覽器擴充功能與內建測速流使用） |
| `crates/fluxget-daemon/src/native_host.rs` | Chrome / Edge Native Messaging 原生通訊執行檔（支援自動喚醒桌面主程式） |
| `src-tauri/src/lib.rs` | Tauri v2 桌面視窗生命週期、Win11 Mica 適配、Windows 工作列進度條與系統匣選單 |
| `src-tauri/tauri.conf.json` | 打包設定：繁體中文 NSIS 安裝精靈、Windows 10 WebView2 自動偵測靜默安裝器 |
| `src/components/views/BasicCardListView.tsx` | 基本模式：Windows 11 Fluent 清爽卡片清單 |
| `src/components/views/ProDataTableView.tsx` | 進階模式：IDM 風格高密度可拉欄寬、可排序資料表 |
| `src/components/inspector/TaskInspectorPanel.tsx` | 單任務進階監控器（分段地圖、速度曲線、逐線程明細、協定日誌、即時調校滑桿） |
| `src/components/modals/AddTaskModal.tsx` | 新增下載視窗（自動探測檔案大小與續傳能力、`1～64` 線程與自訂 Cookie/Referer） |
| `browser-extension/` | Chrome 與 Microsoft Edge 自動攔截下載擴充功能與免管理員登錄檔註冊腳本 |
| `.github/workflows/release-windows.yml` | GitHub Actions 雲端自動編譯 Windows 10/11 `setup.exe` 與 `.msi` 安裝包腳本 |

---

## 第二部分：系統架構與核心演算法設計藍圖

### 2.1 整體系統架構圖

```mermaid
flowchart TB
    subgraph Browser["瀏覽器端 (Chrome / Edge)"]
        Ext["Manifest V3 擴充功能 - 攔截連結與攜帶 Cookie / Referer"]
    end

    subgraph Frontend["前端雙模式介面層 (React 19 + WebView2)"]
        MainUI["主視窗 (基本卡片檢視 / IDM 專業表格檢視 一鍵切換)"]
        Inspector["進階任務監控器 (底部抽屜 / 獨立浮動視窗)"]
        Canvas["HTML5 Canvas 動態分段位元組地圖 + 60s 速度曲線"]
        Store["Zustand 狀態庫"]
    end

    subgraph Backend["Rust 核心引擎層 (Tokio Runtime)"]
        IPC["Tauri v2 Commands 與 10Hz Telemetry Channel"]
        Scheduler["佇列排程器與單網域連線池 (HostPool)"]
        Coordinator["動態分段協調器 (1~64 線程 Work-Stealing)"]
        Workers["HTTP Range 非同步 Workers"]
        Limiter["Token Bucket 雙層限速器"]
        DiskIO["NTFS 隨機偏移寫入器 (256KB Buffer + seek_write)"]
        DB[("SQLite 狀態資料庫 (WAL)")]
    end

    subgraph WinOS["Windows 10 / 11 系統整合層"]
        NativeHost["Native Messaging Bridge (未啟動時自動喚醒主程式)"]
        WinAPI["Win32 整合 (系統匣 / 工作列進度 / Mica 材質 / 系統代理)"]
        NTFS[("Windows 檔案系統 (.fluxpart 稀疏檔)")]
    end

    Ext <-->|"Native Messaging / Local RPC"| NativeHost
    NativeHost --> IPC
    MainUI <--> Store
    Inspector <--> Store
    Store <-->|"Invoke / Channel"| IPC
    Inspector --> Canvas
    MainUI --> Canvas
    IPC <--> Scheduler
    Scheduler --> Coordinator
    Coordinator --> Workers
    Workers --> Limiter
    Limiter --> DiskIO
    DiskIO --> NTFS
    Coordinator --> DB
    IPC --> WinAPI
```

### 2.2 動態工作竊取（Work-Stealing）不斷線對半切分流程

```mermaid
sequenceDiagram
    participant C as 分段協調器
    participant W1 as Worker 1 慢速連線
    participant W2 as Worker 2 快速連線
    participant S as 遠端伺服器
    participant F as 本地稀疏檔

    C->>S: GET Range: bytes=0-0 探測支援度與總大小
    S-->>C: 206 Partial Content 總大小 128 MB
    C->>F: 建立 .fluxpart 並啟用 FSCTL_SET_SPARSE

    par 階梯式平滑升檔啟動下載
        C->>W1: 指派區段 0 MB 至 64 MB
        W1->>S: GET Range: bytes=0-67108863
        W1->>F: 持續寫入中 (目前進度 24 MB，剩餘 40 MB)
    and
        C->>W2: 指派區段 64 MB 至 128 MB
        W2->>S: GET Range: bytes=67108864-134217727
        W2->>F: 高速寫入完成
    end

    W2-->>C: 回報 64 MB 至 128 MB 已完成
    Note over C,W1: 偵測到 W1 剩餘 40 MB 大於最小切分門檻 1 MB
    C->>W1: 原子修改 W1 終點 AtomicU64 為 44 MB (不斷開原連線)
    C->>W2: 指派新切分區段 44 MB 至 64 MB
    W2->>S: GET Range: bytes=46137344-67108863
    W1-->>C: 讀滿至 44 MB 自然停讀結束
    W2-->>C: 讀滿至 64 MB 結束
    C->>F: 全區段 SHA-256 校驗通過，原子重新命名為正式檔案
```

---

## 第三部分：Windows 10 / Windows 11 安裝與使用說明

### 3.1 直接執行免安裝綠色版（`FluxGet-Windows10-11-Portable-x64.zip`）
1. 將 `FluxGet-Windows10-11-Portable-x64.zip` 解壓縮至任意資料夾（例如 `D:\FluxGet`）。
2. 直接雙擊 **`FluxGet.exe`** 即可啟動桌面版主程式！
   * **Windows 11**：系統已內建 Microsoft Edge WebView2，雙擊即開。
   * **Windows 10**：絕大多數已安裝 Edge 的電腦可直接開啟；若為精簡版 Win10 提示缺少 WebView2，請執行微軟官方 `MicrosoftEdgeWebview2Setup.exe` 或改用下方自動打包的 `FluxGet_x64-setup.exe` 安裝包（安裝時會自動靜默補齊）。

### 3.2 啟用 Chrome / Microsoft Edge 瀏覽器自動接管
1. 開啟瀏覽器輸入 `edge://extensions` 或 `chrome://extensions`，開啟右上角**「開發人員模式」**。
2. 點擊**「載入未封裝項目」**，選擇解壓縮目錄內的 `browser-extension` 資料夾。
3. （選配：支援主程式關閉時自動喚醒）複製擴充功能卡片上的 `ID` 字串，在 PowerShell 執行：
   ```powershell
   .\browser-extension\install-windows-host.ps1 -ExtensionId "你的擴充功能ID" -NativeHostExePath ".\fluxget-native-host.exe"
   ```

---

## 第四部分：未來如何持續更新、改版與擴充功能

本專案採用標準模組化結構，方便你未來隨時修改功能、升級版本或交由 AI 接手擴充：

### 4.1 在你自己的 Windows 電腦上修改與重新打包安裝檔（`setup.exe`）
1. 安裝環境（只需一次）：
   * 安裝 [Node.js LTS](https://nodejs.org/)
   * 安裝 [Rust (`rustup-init.exe`)](https://rustup.rs/) 與 Visual Studio C++ Build Tools
2. 解壓縮完整原始碼包 `FluxGet-Full-Updatable-Project.zip`，直接雙擊裡面的 **`scripts\build-windows-installer.bat`**（或在終端機執行）：
   ```powershell
   npm install
   # 開啟即時熱重載開發模式（邊改介面邊看效果）
   npx tauri dev

   # 編譯正式版繁體中文安裝程式 (NSIS setup.exe + MSI)
   npx tauri build
   ```
   產出的安裝包位於：`target\release\bundle\nsis\FluxGet_0.1.0_x64-setup.exe`。

### 4.2 透過 GitHub 雲端自動打包新版本（免本機編譯環境）
專案已內建 `.github/workflows/release-windows.yml`：
1. 將原始碼推上你的私人或公開 GitHub 儲存庫。
2. 每次改完程式碼，更新 `src-tauri/tauri.conf.json` 與 `Cargo.toml` 的版本號（例如改為 `0.2.0`），打上標籤推送：
   ```bash
   git add .
   git commit -m "feat: 升級至 v0.2.0"
   git tag v0.2.0
   git push origin main --tags
   ```
3. GitHub Actions 會自動在微軟官方 Windows 雲端機器跑完測試並編譯出 `FluxGet_0.2.0_x64-setup.exe` 供你下載！

### 4.3 常見客製化與進階擴充修改指南

| 未來想調整或新增的方向 | 對應修改檔案位置 | 作法提示 |
| :--- | :--- | :--- |
| **調整最高線程上限（例如開放至 128）** | `crates/fluxget-core/src/models.rs` | 修改 `pub const MAX_CONNECTIONS: u8 = 64;` 與前端滑桿 `max={64}` |
| **調整磁碟寫入緩衝區大小（例如改為 1 MB）** | `crates/fluxget-core/src/disk.rs` | 修改 `pub const WRITE_BUFFER_SIZE: usize = 256 * 1024;` |
| **新增自動歸檔副檔名規則** | `crates/fluxget-core/src/models.rs` | 於 `Category::from_filename` 加入新副檔名對應 |
| **新增 HLS (`.m3u8`) 串流影片下載合併** | 新增 `crates/fluxget-core/src/hls.rs` | 解析 `.m3u8` 分片清單後複用 `HostPool` 與多線程 Worker 併發抓取 `.ts` 分片並呼叫 `ffmpeg` 封裝為 `.mp4` |
| **加入軟體內一鍵自動檢查更新（Auto-Update）** | `src-tauri/Cargo.toml` & `tauri.conf.json` | 啟用官方 `tauri-plugin-updater`，指向你的 GitHub Releases `latest.json` 即可支援線上升級 |
| **新增完成後自動關機／防毒掃描** | `crates/fluxget-core/src/coordinator.rs` | 於 `Outcome::Completed` 分支呼叫 Windows `MpCmdRun.exe -Scan` 或 `shutdown /s /t 60` |

### 4.4 未來請 AI 接力開發時的「快速上下文指令」
日後若你想新增第 2、第 3 階段功能，只需將 `FluxGet-Full-Updatable-Project.zip`（或本 `.md` 手冊）上傳給 AI，並輸入：
> 「這是我的 FluxGet 多線程下載器專案（Rust `fluxget-core` + Tauri v2 + React 19），請先閱讀 `FluxGet_完整設計規劃與開發更新手冊.md` 了解現有模組架構，並幫我在現有基礎上新增：＿＿＿＿＿＿（例如：m3u8 串流影片嗅探下載 / 批次規則下載 / 排程時段下載）。」
