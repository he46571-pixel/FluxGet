# FluxGet（極流下載器）— Windows 10/11 多線程下載器系統設計規劃書

* **專案代號 / 識別碼**：**FluxGet**（`com.fluxget.app`｜未完成暫存檔副檔名：`.fluxpart`）
* **目標平台**：**Windows 11（原生 Mica 現代視覺整合）** 與 **Windows 10（1809+ 完整向下相容）**

本規劃設計一款對標 **IDM（Internet Download Manager）** 與 **FDM** 的桌面多線程下載器，兼具**「日常簡潔清爽」與「硬核進階監控」雙模式介面**，並從底層解決傳統下載器在大檔案「99% 合併卡死」與「高頻進度更新拖慢介面」的痛點。

---

## 1. 定案技術棧總覽

| 層級 | 定案技術 / Crate | 選型理由與定位 |
| :--- | :--- | :--- |
| **桌面框架** | **Tauri v2** | 安裝包僅約 5～8 MB，記憶體佔用極低，原生支援多視窗（獨立下載監控窗）、系統匣、工作列進度條與單一實例鎖定。 |
| **前端核心** | **React 19 + TypeScript + Vite + Tailwind CSS v4** | 元件生態最完整，結合 `Radix UI`（`shadcn/ui`）打造貼合 Windows 11 Fluent Design 的無障礙互動、右鍵選單與快捷鍵體驗。 |
| **狀態與高密度表格** | **`Zustand` + `@tanstack/react-table` + `@tanstack/react-virtual`** | `Zustand` 局部訂閱隔離每秒 10 次的高頻遙測更新；`TanStack Table + Virtual` 支撐專業模式下可調欄寬、排序與上萬筆任務的零掉幀虛擬滾動。 |
| **非同步核心** | **Rust + `tokio`** | 多執行緒 Work-Stealing 非同步執行期，以極低 CPU 開銷同時維持數十條高速連線與磁碟寫入。 |
| **網路層** | **`reqwest` + `rustls` (`rustls-platform-verifier`)** | 支援 HTTP/1.1、HTTP/2、自動重導向與串流讀取；整合 **Windows 系統憑證庫**，相容企業網路與防毒憑證環境。 |
| **持久化儲存** | **`sqlx`（SQLite WAL 模式）** | 本地紀錄任務清單與每個分段的即時 Offset；WAL 模式支援高併發寫入，斷電或強制關機也不損毀紀錄。 |
| **Windows 系統層** | **`windows-sys` + `window-vibrancy`** | 呼叫 Win32 API 實作 NTFS 稀疏檔案（Sparse File）、讀取系統 Proxy 設定、以及 Win11 Mica 背景材質與 Win10 自動降級。 |

---

## 2. 系統整體架構

```mermaid
flowchart TB
    subgraph Browser["瀏覽器端 (Chrome / Edge)"]
        Ext["Manifest V3 擴充功能 - 攔截連結與攜帶 Cookie / Referer"]
    end

    subgraph Frontend["前端雙模式介面層 (React 19 + WebView2)"]
        MainUI["主視窗 (簡潔卡片檢視 / IDM 專業表格檢視 一鍵切換)"]
        Inspector["進階任務監控器 (底部抽屜 / 獨立浮動子視窗)"]
        Canvas["HTML5 Canvas 動態分段位元組圖 + 速度曲線"]
        Store["Zustand 狀態庫 (Selector 高頻隔離)"]
    end

    subgraph Backend["Rust 核心引擎層 (Tokio Runtime)"]
        IPC["Tauri v2 Commands 與 10Hz Telemetry Channel"]
        Scheduler["佇列排程器與單網域連線池 (HostPool)"]
        Coordinator["動態分段協調器 (Work-Stealing Manager)"]
        Workers["HTTP Range 非同步 Workers (含協議交握日誌)"]
        Limiter["Token Bucket 限速器 (全域 / 單任務)"]
        DiskIO["NTFS 隨機偏移寫入器 (256KB Buffer + seek_write)"]
        DB[("SQLite 狀態資料庫 (WAL)")]
    end

    subgraph WinOS["Windows 10 / 11 系統整合層"]
        NativeHost["Native Messaging Bridge (支援未啟動時喚醒主程式)"]
        WinAPI["Win32 整合 (系統匣 / 工作列進度 / Mica 材質 / 系統代理)"]
        NTFS[("Windows 檔案系統 (.fluxpart 稀疏檔)")]
    end

    Ext <-->|"Native Messaging / Local IPC"| NativeHost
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

---

## 3. 核心下載引擎設計（超越傳統 IDM 的關鍵機制）

### 3.1 探測與協議協商（Probe Phase）
新增網址時，引擎先發送帶有瀏覽器 `User-Agent`、`Cookie`、`Referer` 的探測請求（優先使用 `GET Range: bytes=0-0`，避免部分雲端硬碟或簽名網址拒絕 `HEAD` 請求）：
1. **解析真實檔名**：依序解析 `Content-Disposition`（含 RFC 5987 `filename*=UTF-8''` 編碼）→ 重導向後最終 URL 路徑 → MIME Type 補齊副檔名，並過濾 Windows 非法字元（`< > : " / \ | ? *` 及 `CON`、`NUL` 等保留字）。
2. **判斷分段能力**：檢查 `206 Partial Content` 或 `Accept-Ranges: bytes` 以及 `Content-Length`。若伺服器不支援分段或未知長度，自動平滑退回**單線程串流模式**。
3. **記錄一致性指紋**：儲存 `ETag` 與 `Last-Modified`，供後續斷點續傳驗證遠端檔案是否被更新過。

### 3.2 動態工作竊取分段（Dynamic Work-Stealing Segmentation）
固定等分（例如死板切成 8 等份）常因其中 1 條 TCP 連線被限速而拖慢最後 5%。本引擎採用**無縫原子截斷的動態對半切分演算法**：

```mermaid
sequenceDiagram
    participant C as 分段協調器
    participant W1 as Worker 1 慢速連線
    participant W2 as Worker 2 快速連線
    participant S as 遠端伺服器
    participant F as 本地稀疏檔

    C->>S: GET Range: bytes=0-0 探測支援度與總大小
    S-->>C: 206 Partial Content 總大小 100 MB
    C->>F: 建立 .part 並啟用 NTFS Sparse 與預配置 100 MB

    par 初始分段併發下載
        C->>W1: 指派區段 0 MB 至 50 MB
        W1->>S: GET Range: bytes=0-52428799
        W1->>F: 持續寫入中 (目前進度 20 MB，剩餘 30 MB)
    and
        C->>W2: 指派區段 50 MB 至 100 MB
        W2->>S: GET Range: bytes=52428800-104857599
        W2->>F: 高速寫入完成
    end

    W2-->>C: 回報 50 MB 至 100 MB 已完成
    Note over C,W1: 掃描發現 W1 剩餘 30 MB 大於最小切分門檻 2 MB
    C->>W1: 原子修改 W1 終點 AtomicU64 為 35 MB (不斷開原連線)
    C->>W2: 指派新切分區段 35 MB 至 50 MB
    W2->>S: GET Range: bytes=36700160-52428799
    W1-->>C: 讀滿至 35 MB 自動收尾結束
    W2-->>C: 讀滿至 50 MB 結束
    C->>F: 全區段校驗通過，原子重新命名為正式檔案
```

> [!TIP]
> **為什麼修改 `AtomicU64` 終點比傳統重連更快？**
> 當慢速的 Worker 1 被切走後半段時，我們不需要中斷 Worker 1 原本已經建立好的 TCP/TLS 連線，只需將其共享的 `end_offset` 原子縮小到中點，Worker 1 讀到中點就會自然停下；同時空閒的 Worker 2 立即對後半段發起新連線支援，達到**零位元組浪費、零斷線重連懲罰**。

### 3.3 Windows NTFS 稀疏檔案「零合併」直接寫入
傳統 IDM 會把 16 個分段存成 16 個暫存檔，下載到 99% 時再重新讀寫合併成單一檔案——遇到 50 GB 遊戲壓縮包時電腦會嚴重卡頓數分鐘。

本架構針對 Windows 最佳化：
1. 建立 `<檔名>.fluxpart` 後，透過 `windows-sys` 呼叫 `DeviceIoControl(..., FSCTL_SET_SPARSE, ...)` 將檔案標記為 **NTFS 稀疏檔案**，接著執行 `set_len(total_size)`。**即使檔案高達 100 GB，建立耗時也是 0 毫秒（不會預先寫零卡死硬碟），且不需要系統管理員權限**。
2. 每個 Worker 配備獨立的 **256 KB 記憶體緩衝區（Write Buffer）**，集滿後透過 Rust Windows 專屬擴充 `std::os::windows::fs::FileExt::seek_write`（底層對應 Win32 `WriteFile` + `OVERLAPPED` 偏移量）直接無鎖併發寫入同一個檔案的不同區段。
3. **100% 完成瞬間只需一次 `fs::rename`** 改掉副檔名即可秒完成，徹底消除「99% 合併卡死」。
4. **相容性保護**：若偵測到目標路徑為 `FAT32` / `exFAT` 隨身碟（不支援 NTFS Sparse），自動切換為標準偏移寫入模式。

### 3.4 斷點續傳、1～64 線程防封鎖自適應與雙層限速
* **線程上限與依檔案大小智慧配額（1 ～ 64 線程）**：
  * 一般模式預設 **16 線程**，進階模式開放手動拉高至 **64 線程**（超過 32 線程時 UI 顯示橘色「高併發防封鎖提醒」）。
  * **智慧檔案大小配額**：`< 2 MB` 自動單線程直連（省去多餘 TLS 交握開銷）；`2 MB ～ 20 MB` 自動上限 4 線程；`20 MB ～ 100 MB` 上限 8 線程；`> 100 MB` 大檔才開滿設定的 16～64 線程（最小動態切分門檻 `MIN_SPLIT_SIZE = 1 MB`）。
* **四道防伺服器封鎖（Anti-Ban）保護機制**：
  1. **階梯式平滑升檔（Gradual Ramp-up）**：啟動任務時絕不瞬間同時轟出 32/64 個請求（避免觸發 Cloudflare / WAF 的 CC 攻擊防護），而是採 `1 條探測 -> 4 條 -> 8 條 -> 16 條 -> 目標上限`，每階間隔 `150ms ~ 200ms` 平滑加開。
  2. **異常自動煞車降檔（Auto-Fallback）**：任一 Worker 若收到 `429 Too Many Requests`、`503 Service Unavailable` 或連續 `TCP Reset`，協調器立即凍結加開線程，執行指數退避（Exponential Backoff + Jitter）並自動將該任務併發上限折半降檔（最低保底退回 1 線程安全完賽），保護家用 IP 不被黑名單封鎖。
  3. **同網域總連線池鎖定（`HostPool`）**：區分「單任務線程數」與「同網站總連線數」（預設單一網域同時上限 16～24 條），即使同時排入 10 個同網站檔案也不會塞爆對方伺服器或家用分享器 NAT 表。
  4. **安全續傳校驗**：恢復下載時攜帶 `If-Range: <ETag>`（或比對 `ETag` / `Last-Modified`）；若遠端檔案已改版（回傳 `200 OK` 而非 `206`），自動重置進度重新下載，杜絕新舊資料混寫損毀。
* **雙層限速器**：採用 Token Bucket（令牌桶）演算法，支援**全域總速度上限**與**單一任務速度上限**即時無縫調整，不需重啟連線。

---

## 4. Windows 11 與 Windows 10 相容性專屬設計

為了在 Windows 11 呈現最新原生質感，同時確保各版本 Windows 10（含未更新的企業版 / 舊版 1809+）穩定流暢執行，系統在啟動時會自動偵測 OS Build Number 進行差異化適配：

| 系統特性 | Windows 11（Build >= 22000） | Windows 10（Build < 22000）相容方案 |
| :--- | :--- | :--- |
| **WebView2 執行環境** | 系統內建，零額外下載直接啟動 | NSIS 安裝包內建 **WebView2 Bootstrapper** 偵測，若缺少則於安裝時自動靜默補齊 |
| **視窗材質與圓角** | 啟用原生 **Mica 雲母材質**、原生圓角邊框與最大化按鈕 **Snap Layouts 貼齊佈局** | 自動降級為高對比純色 Fluent 介面（避免舊版 Win10 Acrylic 拖曳視窗卡頓 Bug），支援深淺色跟隨系統 |
| **工作列圖示進度** | 透過 Tauri `ProgressBarState`（底層 `ITaskbarList3`）顯示綠（下載中）/ 黃（暫停）/ 紅（錯誤）進度條 | **100% 完整支援**（Win10 工作列行為一致） |
| **系統代理與憑證** | 自動讀取 `HKCU\...\Internet Settings` 系統 Proxy 與 Windows 根憑證庫 | **100% 完整支援**（相容 VPN / 公司代理工具） |
| **常駐與開機自啟** | 關閉視窗縮小至系統匣（System Tray）、單一實例喚醒、登錄檔開機靜默啟動（`--minimized`） | **100% 完整支援** |
| **安全與通知** | 下載完成發送原生 Windows Toast 通知；可選寫入 `Zone.Identifier`（Mark of the Web）交由 SmartScreen 防護 | **100% 完整支援** |

---

## 5. 雙模式 UI/UX 設計（基本清爽 ＋ 進階專業兼具）

為了同時滿足「日常一鍵無腦下載」與「像 IDM 般深入檢視每條線程細節」的需求，介面採用**「雙檢視切換 ＋ 可拆離進階監控器」**架構：

### 5.1 主視窗一鍵雙檢視切換（共用同一份即時狀態）
* **基本模式（Fluent 卡片檢視 — 預設）**
  * 視覺對標 Windows 11 原生設定介面，每筆任務以乾淨卡片呈現：檔案類型圖示、檔名、單條流暢進度條、已下載/總大小、即時速度、剩餘時間，以及直覺的「暫停 / 繼續 / 開啟資料夾」懸停按鈕。
* **進階模式（IDM 專業高密度表格檢視）**
  * 頂部工具列一鍵切換為 `@tanstack/react-table` 多欄位資料表，支援欄位寬度拖曳、點擊排序與虛擬滾動：
  * 完整欄位：`檔名`、`檔案大小`、`進度 %`、`內嵌迷你分段條`、`即時速度`、`剩餘時間 (ETA)`、`活躍線程數 (如 16/16)`、`斷點續傳支援 (Yes/No)`、`狀態`、`來源網域`、`建立時間`。

### 5.2 單任務「進階即時監控器」（Pro Task Inspector）
點擊任一任務可展開**底部詳細資訊抽屜**，或雙擊任務彈出**獨立 Tauri 子視窗**（完整保留 IDM 經典「獨立下載進度小視窗」習慣，並升級現代視覺）：
1. **即時動態分段地圖（Live Segment Map `<canvas>`）**：以色塊即時渲染整個檔案的位元組區間（已寫入、各 Worker 正在填充點、未分配空白區），肉眼可見動態對半切分（Work-Stealing）過程，並附帶近 60 秒即時速度折線圖。
2. **逐線程連線明細表（Per-Worker Connections）**：即時列出 `#1 ~ #32` 每一條連線負責的 `Byte Range`、單線已下載量、單線速度與連線狀態（`TLS 交握中` / `高速接收中` / `動態支援切分` / `指數退避重試中` / `已完成`）。
3. **HTTP 協定與交握日誌（Protocol & Header Log）**：可檢視探測與分段請求的 `GET`、`206 Partial Content`、`ETag`、重導向紀錄與伺服器錯誤回應，方便進階除錯（例如排查 Cookie 失效或伺服器限流）。
4. **單任務獨立控制**：在不中斷下載的情況下，即時拉動滑桿調整「此任務專屬限速」或增減「最大線程上限」，並可勾選「下載完成後自動開啟檔案 / 計算 SHA-256 校驗碼」。

---

## 6. 資料儲存與前後端高頻通訊設計

### 6.1 SQLite 資料表結構（核心欄位）
* **`tasks`（下載任務表）**：`id (UUID)`、`url`、`final_url`、`filename`、`save_dir`、`total_bytes`、`downloaded_bytes`、`status (Queued / Downloading / Paused / Completed / Error)`、`supports_range`、`etag`、`last_modified`、`max_connections`、`speed_limit_bps`、`headers_json (Cookie/Referer/UA)`、`category`、`sha256_expected`、`created_at`、`completed_at`。
* **`segments`（分段進度表）**：`id`、`task_id`、`start_offset`、`current_offset`、`end_offset`、`state (Idle / Active / Completed)`。
  * *寫入策略*：記憶體中即時更新原子計數器，每 **500ms** 批次寫入一次 SQLite Checkpoint，並在按「暫停」或程式關閉時立即 Flush，兼顧 SSD 壽命與斷電安全。
* **`settings`（偏好設定表）**：預設檢視模式（基本/進階）、預設儲存路徑、分類規則（壓縮檔/影片/文件/程式自動歸檔）、最大同時下載任務數、預設每任務線程數（預設 16，支援 1～32）、全域限速值、剪貼簿監聽開關。

### 6.2 10Hz 批次遙測（避免前端卡頓）
若以 100 MB/s 下載，每秒會產生數千次網路封包讀取，若每次都觸發 IPC 會直接塞爆前端。
* **後端分級聚合**：Rust 端透過獨立的 `100ms` 定時器（10 FPS）計算平滑移動平均速度（EMA Speed），平時僅推送清單摘要；當使用者打開某任務的「進階監控器」時，才按需訂閱該任務的逐線程明細與交握日誌，透過 **Tauri v2 `Channel`** 高效推送。
* **前端 Canvas 渲染**：動態分段地圖與速度折線皆採用 HTML5 `<canvas>` 繪製，即使開滿 32 線程也只有 1 個 DOM 節點，主視窗捲動維持 60 FPS。

---

## 7. 瀏覽器自動接管設計（Chrome / Edge 擴充功能）

> [!IMPORTANT]
> 許多網站（如企業內網、論壇附件、私有雲端）的下載連結綁定了登入 `Cookie` 與防盜連 `Referer`，單純複製網址貼上會收到 `403 Forbidden`。因此瀏覽器整合必須連同認證標頭一併移交。

1. **Manifest V3 擴充功能**：監聽 `chrome.downloads.onCreated`，符合指定副檔名（如 `.zip`, `.7z`, `.exe`, `.iso`, `.mp4`）或超過指定大小時，自動取消瀏覽器內建下載，並透過 `chrome.cookies.getAll` 擷取該網域 Cookie 與 Referer。
2. **Native Messaging + Local IPC 雙保險**：
   * Windows 安裝包會在 `HKCU\Software\Google\Chrome\NativeMessagingHosts` 與 `Microsoft\Edge\NativeMessagingHosts` 寫入設定（無需管理員權限）。
   * **即使 FluxGet 桌面主程式當下沒開**，點擊網頁下載時 Chrome/Edge 也會透過 Native Messaging 自動喚醒主程式並彈出「新增下載確認視窗」（支援簡潔一鍵下載，也可展開「進階選項」自訂線程數、Header 與分類路徑）。

---

## 8. 定案專案目錄結構

```text
fluxget/
├── src/                                  # 前端介面 (React 19 + TypeScript + Tailwind v4)
│   ├── components/
│   │   ├── views/
│   │   │   ├── BasicCardListView.tsx     # 基本模式：Fluent 清爽卡片列表
│   │   │   └── ProDataTableView.tsx      # 進階模式：IDM 風格 TanStack 高密度表格
│   │   ├── inspector/
│   │   │   ├── TaskInspectorPanel.tsx    # 進階監控器（支援底部抽屜與獨立子視窗）
│   │   │   ├── SegmentMapCanvas.tsx      # 動態分段位元組地圖 (Canvas)
│   │   │   ├── WorkerStatusTable.tsx     # 逐線程 (#1~#32) 即時連線明細表
│   │   │   └── ProtocolLogViewer.tsx     # HTTP Range / 206 / ETag 交握日誌
│   │   ├── modals/
│   │   │   └── AddTaskModal.tsx          # 新增下載彈窗 (基本資訊 + 可展開進階 Header/線程設定)
│   │   └── layout/
│   │       ├── Sidebar.tsx               # 狀態篩選與檔案自動分類側邊欄
│   │       └── Titlebar.tsx              # 自訂標題列 (相容 Win11 Snap Layouts 與 Win10)
│   ├── stores/                           # Zustand 狀態管理與按需遙測訂閱器
│   └── ipc/                              # 型別安全的 Tauri v2 Commands / Channels 封裝
├── src-tauri/                            # Rust 後端與核心引擎
│   ├── src/
│   │   ├── engine/
│   │   │   ├── coordinator.rs            # 單任務生命週期與 Work-Stealing 動態切分
│   │   │   ├── worker.rs                 # HTTP Range 串流讀取、重試退避與協議日誌
│   │   │   ├── disk.rs                   # Windows NTFS Sparse File (.fluxpart) 與緩衝寫入
│   │   │   ├── limiter.rs                # 全域與單任務 Token Bucket 限速器
│   │   │   └── scheduler.rs              # 佇列管理與同網域連線池控制
│   │   ├── storage/                      # SQLite WAL 資料庫讀寫與斷點恢復
│   │   ├── platform/                     # Win10/11 版本偵測、Mica 降級、系統匣、Proxy
│   │   ├── bridge/                       # Native Messaging / 瀏覽器接管接收端
│   │   └── commands.rs                   # 暴露給前端的 Tauri IPC API
│   └── tauri.conf.json                   # com.fluxget.app、NSIS 安裝包與 WebView2 設定
├── browser-extension/                    # Chrome & Edge Manifest V3 自動接管擴充功能
└── .github/workflows/
    └── release-windows.yml               # 自動建置簽章 Windows 10/11 x64 exe 與 NSIS 安裝包
```

---

## 9. 定案分階段開發路線圖（Roadmap）

每一階段完成後皆為可獨立編譯與測試的完整版本：

* **第一階段：核心引擎 ＋ 雙模式桌面版（優先打造完整體驗）**
  * 完成 Rust 多線程動態分段引擎（含 `AtomicU64` 無縫動態切分）、Windows NTFS 稀疏檔零合併寫入、SQLite 斷點續傳與雙層限速器。
  * 完成 **React 19 雙模式主視窗**（「基本卡片模式」與「進階 IDM 專業表格模式」一鍵切換）、新增任務彈窗（含 URL 即時探測檔案大小與續傳能力）。
  * 完成 **單任務進階即時監控器**（Canvas 動態分段地圖、逐線程連線明細表、HTTP 協定交握日誌，支援抽屜與獨立小視窗）。
  * 完成 Windows 10/11 外觀自動適配、工作列圖示進度條與縮小至系統匣。
* **第二階段：瀏覽器自動接管 ＋ 自動化管理版**
  * 開發 **Chrome / Edge Manifest V3 擴充功能** 與 Windows Native Messaging 自動喚醒橋接（完整攜帶 Cookie / Referer）。
  * 實作剪貼簿網址自動偵測、批次序列網址下載、佇列排程與依副檔名自動歸檔資料夾。
  * 完成支援 Win10（含 WebView2 自動補齊）與 Win11 的 **NSIS 繁體中文安裝包（`FluxGet-Setup.exe`）** 與 GitHub Actions 自動打包流程。
* **第三階段：進階旗艦擴充版**
  * 整合無加密 HLS（`.m3u8`）多線程分段串流影片下載與自動封裝。
  * 下載完成自動計算 `SHA-256` / `MD5` 校驗、完成後自動關機 / 呼叫 Windows Defender 掃毒。

