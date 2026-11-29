# FluxGet 極流下載器

專為 **Windows 11（原生 Mica 雲母材質整合）與 Windows 10（1809+ 向下相容）** 打造的高速多線程下載管理器，採用 **Rust + Tauri v2 + React 19 + TypeScript** 建構。

## 核心特色

1. **`1 ～ 64` 線程動態工作竊取分段（Dynamic Work-Stealing）**
   - 支援 HTTP `Range` (`206 Partial Content`) 多線程併發下載。
   - 當快速線程提早完成時，透過 `AtomicU64` 原子截斷慢速線程的終點偏移量並對半切分支援，**零斷線重連開銷、零位元組浪費**。
2. **Windows NTFS 稀疏檔案「零合併」直接落盤（Zero-Merge Sparse I/O）**
   - 呼叫 Win32 `DeviceIoControl(FSCTL_SET_SPARSE)` 預配置 `.fluxpart` 稀疏檔，搭配每線程 `256 KB` 緩衝區與 `FileExt::seek_write` 無鎖隨機偏移寫入，100% 完成瞬間原子重新命名，徹底解決傳統 IDM 在大檔案「99% 合併卡死硬碟」的問題。
3. **四道防伺服器封鎖保護（Anti-Ban Protection）**
   - **階梯式平滑升檔（Gradual Ramp-up）**：`1 → 4 → 8 → 16 → 32 → 64` 平滑擴增連線，避免觸發 WAF / Cloudflare CC 防護。
   - **異常自動煞車降檔（Auto-Fallback）**：偵測到 `HTTP 429 / 503` 時立即自動將併發上限折半降檔並指數退避，保護家用 IP 不被封鎖。
   - **單網域總連線池鎖定（`HostPool`）**：跨任務控管同一網域總連線數，避免塞爆分享器 NAT 表。
   - **安全續傳校驗**：SQLite WAL 模式每 500ms 持久化斷點偏移，續傳時透過 `If-Range: <ETag>` 防止遠端改版混寫損毀，完成後自動計算 `SHA-256` 雜湊。
4. **雙模式介面 ＋ IDM 風格可拆離進階監控器**
   - 主畫面支援一鍵切換 **基本 Fluent 卡片檢視** 與 **進階 IDM 多欄可調寬度表格檢視**。
   - 內建 **進階即時監控器**（支援底部抽屜與雙擊彈出獨立視窗）：包含 `<canvas>` 即時位元組區塊地圖、60 秒速度曲線、`#1～#64` 逐線程連線表與 HTTP 交握防封鎖日誌。
5. **Chrome / Microsoft Edge 自動接管擴充功能（`browser-extension/`）**
   - Manifest V3 擴充功能自動攔截瀏覽器大檔下載，連同登入 `Cookie`、`Referer`、`User-Agent` 移交 FluxGet，並支援 Native Messaging 自動喚醒主程式。

---

## 在 Windows 10 / 11 本機編譯與打包安裝程式

### 環境需求
- Rust Stable (`x86_64-pc-windows-msvc`) + Visual Studio C++ Build Tools
- Node.js 22+

### 開發與打包指令
```powershell
# 1. 安裝前端相依套件
npm install

# 2. 啟動桌面開發視窗
npx tauri dev

# 3. 產出正式版 Windows 10/11 繁體中文安裝包 (NSIS setup.exe 與 MSI)
npx tauri build
```
打包完成後，安裝檔位於 `target/release/bundle/nsis/FluxGet_0.1.0_x64-setup.exe`（內建 Windows 10 WebView2 自動偵測與靜默補齊機制）。
