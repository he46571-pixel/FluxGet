import React from 'react';
import {
  BarChart3,
  Boxes,
  Cloud,
  Command,
  Download,
  Eye,
  FolderSync,
  Gauge,
  Globe,
  HardDrive,
  LayoutList,
  Magnet,
  Moon,
  PanelBottomClose,
  Pause,
  PictureInPicture2,
  Play,
  Plus,
  Settings,
  ShieldCheck,
  Smartphone,
  Sun,
  Table2,
  Video,
  VolumeX,
  Zap,
} from 'lucide-react';
import {
  fluxClient,
  isTauriRuntime,
  windowHideToTray,
} from '../../ipc/client';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { formatSpeed } from '../../utils/format';
import { useT } from '../../utils/i18n';

export const TopHeader: React.FC = () => {
  const t = useT();
  const connected = useDownloadStore((s) => s.connected);
  const viewMode = useDownloadStore((s) => s.viewMode);
  const theme = useDownloadStore((s) => s.theme);
  const uiStyle = useDownloadStore((s) => s.uiStyle);
  const globalSpeedBps = useDownloadStore((s) => s.globalSpeedBps);
  const globalSpeedLimitBps = useDownloadStore((s) => s.globalSpeedLimitBps);
  const btActiveCount = useDownloadStore((s) => s.btActiveCount);
  const btDownloadSpeedBps = useDownloadStore((s) => s.btDownloadSpeedBps);
  const btUploadSpeedBps = useDownloadStore((s) => s.btUploadSpeedBps);
  const cloudTransfers = useDownloadStore((s) => s.cloudTransfers);
  const fullscreenQuietActive = useDownloadStore((s) => s.fullscreenQuietActive);
  const platform = useDownloadStore((s) => s.platform);

  const setViewMode = useDownloadStore((s) => s.setViewMode);
  const toggleTheme = useDownloadStore((s) => s.toggleTheme);
  const toggleUiStyle = useDownloadStore((s) => s.toggleUiStyle);
  const openAddModal = useDownloadStore((s) => s.openAddModal);
  const pauseAll = useDownloadStore((s) => s.pauseAll);
  const resumeAll = useDownloadStore((s) => s.resumeAll);
  const setGlobalSpeedLimit = useDownloadStore((s) => s.setGlobalSpeedLimit);
  const setSettingsModalOpen = useDownloadStore((s) => s.setSettingsModalOpen);
  const setExtensionGuideOpen = useDownloadStore((s) => s.setExtensionGuideOpen);
  const setBundleModalOpen = useDownloadStore((s) => s.setBundleModalOpen);
  const setGoogleDriveOpen = useDownloadStore((s) => s.setGoogleDriveOpen);
  const setWebdavOpen = useDownloadStore((s) => s.setWebdavOpen);
  const setCloudExplorerOpen = useDownloadStore((s) => s.setCloudExplorerOpen);
  const setCloudSafetyOpen = useDownloadStore((s) => s.setCloudSafetyOpen);
  const setStatsModalOpen = useDownloadStore((s) => s.setStatsModalOpen);
  const openBtModal = useDownloadStore((s) => s.openBtModal);
  const openModelHub = useDownloadStore((s) => s.openModelHub);
  const setCommandPaletteOpen = useDownloadStore((s) => s.setCommandPaletteOpen);
  const setCloudWatchModalOpen = useDownloadStore((s) => s.setCloudWatchModalOpen);
  const setRemoteControlModalOpen = useDownloadStore((s) => s.setRemoteControlModalOpen);

  return (
    <header className="top-header" data-tauri-drag-region>
      <div className="brand-cluster">
        <div className="brand-logo">
          <Zap size={17} />
        </div>
        <div>
          <h1 className="brand-title">
            FluxGet
            <span className="mac-version-pill">{uiStyle === 'apple' ? 'macOS Style' : 'v0.8.0'}</span>
          </h1>
          <div className="brand-sub">
            <span className={`status-dot ${connected ? '' : 'offline'}`} />
            <span>{connected ? 'Rust 核心連線中' : '連線中...'}</span>
            {platform && <span>· Win11 / Win10</span>}
            {fullscreenQuietActive && (
              <span className="badge badge-warning" style={{ fontSize: '10px', padding: '1px 6px' }} title="偵測到全螢幕遊戲／簡報，已自動靜音並限速">
                <VolumeX size={10} /> 全螢幕勿擾中
              </span>
            )}
          </div>
        </div>
      </div>

      <div className="toolbar-actions">
        <button
          id="open-add-task-btn"
          type="button"
          className="btn btn-primary"
          onClick={() => openAddModal('', 'direct')}
        >
          <Plus size={15} /> {t('addDownload')}
        </button>

        <button
          id="open-add-media-btn"
          type="button"
          className="btn"
          onClick={() => openAddModal('', 'media')}
          title="下載 YouTube / B站 / TikTok / IG / X / HLS 串流影音"
        >
          <Video size={14} style={{ color: 'var(--accent-text)' }} /> {t('addMedia')}
        </button>

        <button type="button" className="btn" onClick={() => void resumeAll()} title="開始所有暫停任務">
          <Play size={14} /> {t('resumeAll')}
        </button>

        <button type="button" className="btn" onClick={() => void pauseAll()} title="暫停所有進行中任務">
          <Pause size={14} /> {t('pauseAll')}
        </button>

        <div className="speed-meter-box num-tabular" title="全域即時總下載／上傳速度與全域限速切換">
          <Gauge size={14} style={{ color: 'var(--accent-primary)' }} />
          <span className="speed-meter-value">
            ↓ {formatSpeed(globalSpeedBps + btDownloadSpeedBps)}
          </span>
          {(btUploadSpeedBps > 0 || btActiveCount > 0) && (
            <span
              style={{
                fontSize: '11.5px',
                fontWeight: 600,
                color: '#30d158',
                whiteSpace: 'nowrap',
              }}
              title="BT 即時總上傳速度"
            >
              ↑ {formatSpeed(btUploadSpeedBps)}
            </span>
          )}
          <select
            aria-label="全域速度限制"
            value={String(globalSpeedLimitBps)}
            onChange={(e) => void setGlobalSpeedLimit(Number(e.target.value))}
            style={{
              border: 'none',
              background: 'transparent',
              color: 'var(--text-secondary)',
              fontSize: '11.5px',
              cursor: 'pointer',
              outline: 'none',
            }}
          >
            <option value="0">全速不限</option>
            <option value={String(2 * 1024 * 1024)}>追劇低速 2 MB/s</option>
            <option value={String(5 * 1024 * 1024)}>限速 5 MB/s</option>
            <option value={String(15 * 1024 * 1024)}>限速 15 MB/s</option>
            <option value={String(30 * 1024 * 1024)}>限速 30 MB/s</option>
            <option value={String(60 * 1024 * 1024)}>限速 60 MB/s</option>
          </select>
        </div>
      </div>

      <div className="toolbar-right">
        <div className="segmented-switch" role="group" aria-label="主畫面檢視模式切換">
          <button
            id="switch-basic-view-btn"
            type="button"
            className={`segmented-btn ${viewMode === 'basic' ? 'active' : ''}`}
            onClick={() => setViewMode('basic')}
            title="基本卡片檢視"
          >
            <LayoutList size={13} /> 卡片
          </button>
          <button
            id="switch-pro-view-btn"
            type="button"
            className={`segmented-btn ${viewMode === 'pro' ? 'active' : ''}`}
            onClick={() => setViewMode('pro')}
            title="IDM 專業表格檢視"
          >
            <Table2 size={13} /> 表格
          </button>
        </div>

        {!isTauriRuntime() && (
          <button
            id="open-download-bundle-btn"
            type="button"
            className="btn btn-primary"
            onClick={() => setBundleModalOpen(true)}
            title="下載 Windows 執行檔 (.exe)、完整可更新原始碼與 MD 總手冊"
          >
            <Download size={14} /> 下載軟體與完整專案包
          </button>
        )}

        <div className="segmented-switch" role="group" aria-label="視覺設計風格切換">
          <button
            type="button"
            className={`segmented-btn ${uiStyle === 'apple' ? 'active' : ''}`}
            onClick={toggleUiStyle}
            title={uiStyle === 'apple' ? '目前為 Apple macOS 風格（點擊切換為 Windows 11 風格）' : '目前為 Windows 11 風格（點擊切換為 Apple macOS 風格）'}
          >
            {uiStyle === 'apple' ? '🍎 macOS' : '🪟 Win11'}
          </button>
        </div>

        <button
          id="open-bt-btn"
          type="button"
          className="btn btn-icon"
          style={{ position: 'relative' }}
          onClick={() => openBtModal('')}
          title={
            btActiveCount > 0
              ? `BT 引擎運作中 (${btActiveCount} 項) · ↓ ${formatSpeed(btDownloadSpeedBps)} · ↑ ${formatSpeed(btUploadSpeedBps)}`
              : 'BT 種子 / 磁力連結高速下載引擎（支援挑檔與做種控制）'
          }
        >
          <Magnet size={15} style={{ color: '#bf5af2' }} />
          {btActiveCount > 0 && (
            <span
              style={{
                position: 'absolute',
                top: '-3px',
                right: '-3px',
                minWidth: '15px',
                height: '15px',
                padding: '0 3px',
                borderRadius: '999px',
                background: '#bf5af2',
                color: '#ffffff',
                fontSize: '9.5px',
                fontWeight: 700,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                lineHeight: 1,
              }}
            >
              {btActiveCount}
            </span>
          )}
        </button>

        <button
          id="open-model-hub-btn"
          type="button"
          className="btn"
          style={{ height: '30px', padding: '0 9px', fontSize: '12px' }}
          onClick={() => openModelHub('')}
          title="AI Model Hub & GitHub Releases 智慧下載器 (HuggingFace GGUF / SHA-256)"
        >
          <Boxes size={14} style={{ color: 'var(--accent-primary)' }} /> Model Hub
        </button>

        <button
          id="open-command-palette-btn"
          type="button"
          className="btn"
          style={{ height: '30px', padding: '0 9px', fontSize: '12px' }}
          onClick={() => setCommandPaletteOpen(true)}
          title="全域指令盤與自然語言助理 (Ctrl+K / Cmd+K)"
        >
          <Command size={13} /> Ctrl+K
        </button>

        <button
          id="open-cloud-watch-btn"
          type="button"
          className="btn"
          style={{ height: '30px', padding: '0 9px', fontSize: '12px' }}
          onClick={() => setCloudWatchModalOpen(true)}
          title="雲端自動監看資料夾 (定期掃描 Google Drive / WebDAV 並自動下載新檔案)"
        >
          <Eye size={14} style={{ color: 'var(--accent-primary)' }} /> 雲端監看
        </button>

        <button
          id="open-remote-control-btn"
          type="button"
          className="btn"
          style={{ height: '30px', padding: '0 9px', fontSize: '12px' }}
          onClick={() => setRemoteControlModalOpen(true)}
          title="遠端遙控與 AI MCP 生態 (區網 QR 手機遙控 / Telegram Bot / 內建 MCP Server)"
        >
          <Smartphone size={14} style={{ color: 'var(--accent-primary)' }} /> 遠端 / MCP
        </button>

        <button
          id="open-cloud-explorer-btn"
          type="button"
          className="btn"
          style={{ height: '30px', padding: '0 9px', fontSize: '12px', position: 'relative' }}
          onClick={() => setCloudExplorerOpen(true)}
          title="統一雲端與儲存空間總管（多帳號 Google Drive / WebDAV / SMB / 雲對雲串流傳輸）"
        >
          <FolderSync size={14} style={{ color: 'var(--accent-primary)' }} /> 雲端總管
          {cloudTransfers.some((ct) => ct.status === 'transferring' || ct.status === 'queued') && (
            <span className="badge badge-accent" style={{ fontSize: '10px', padding: '0 5px' }}>
              {cloudTransfers.filter((ct) => ct.status === 'transferring' || ct.status === 'queued').length}
            </span>
          )}
        </button>

        <button
          id="open-gdrive-btn"
          type="button"
          className="btn btn-icon"
          onClick={() => setGoogleDriveOpen(true)}
          title="Google Drive 雲端硬碟高速直連"
        >
          <Cloud size={15} style={{ color: 'var(--accent-text)' }} />
        </button>

        <button
          id="open-webdav-btn"
          type="button"
          className="btn btn-icon"
          onClick={() => setWebdavOpen(true)}
          title="WebDAV NAS / OpenList 直連（Synology / QNAP / OpenList）"
        >
          <HardDrive size={15} style={{ color: '#30d158' }} />
        </button>

        <button
          id="open-cloud-safety-btn"
          type="button"
          className="btn"
          style={{ height: '30px', padding: '0 9px', fontSize: '12px' }}
          onClick={() => setCloudSafetyOpen(true)}
          title="查看 Google Drive / Rclone 配額上限與各類網站建議線程數安全指南"
        >
          <ShieldCheck size={14} style={{ color: '#38bdf8' }} /> 安全規則
        </button>

        <button
          id="open-stats-btn"
          type="button"
          className="btn btn-icon"
          onClick={() => setStatsModalOpen(true)}
          title="歷史頻寬統計儀表板 & 清單匯入匯出 (.txt / .json)"
        >
          <BarChart3 size={15} />
        </button>

        <button
          type="button"
          className="btn btn-icon"
          onClick={() => setExtensionGuideOpen(true)}
          title="Chrome / Edge 自動接管擴充功能"
        >
          <Globe size={15} />
        </button>

        {isTauriRuntime() && (
          <button
            id="open-dropzone-btn"
            type="button"
            className="btn btn-icon"
            onClick={() => void fluxClient.openDropzoneWindow()}
            title="開啟 IDM 風格桌面迷你懸浮球（支援拖曳網址立即下載）"
          >
            <PictureInPicture2 size={15} />
          </button>
        )}

        <button
          id="open-settings-btn"
          type="button"
          className="btn btn-icon"
          onClick={() => setSettingsModalOpen(true)}
          title="引擎設定與 Windows 系統資訊"
        >
          <Settings size={15} />
        </button>

        <button
          type="button"
          className="btn btn-icon"
          onClick={toggleTheme}
          title={theme === 'dark' ? '切換為淺色主題' : '切換為深色主題'}
        >
          {theme === 'dark' ? <Sun size={15} /> : <Moon size={15} />}
        </button>

        {isTauriRuntime() && (
          <button
            id="minimize-to-tray-btn"
            type="button"
            className="btn btn-icon"
            onClick={() => void windowHideToTray()}
            title="縮小到最右下角系統匣（背景繼續下載與監聽瀏覽器）"
          >
            <PanelBottomClose size={15} />
          </button>
        )}
      </div>
    </header>
  );
};
