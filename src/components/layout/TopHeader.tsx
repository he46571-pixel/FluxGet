import React from 'react';
import {
  Command,
  Download,
  Globe,
  LayoutList,
  PanelBottomClose,
  Pause,
  PictureInPicture2,
  Play,
  Plus,
  Search,
  Settings,
  ShieldCheck,
  Table2,
  Video,
  X,
} from 'lucide-react';
import {
  fluxClient,
  isTauriRuntime,
  windowHideToTray,
} from '../../ipc/client';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { useT } from '../../utils/i18n';
import { RollingSpeedValue } from '../kinetic/RollingSpeedValue';
import { ThemePickerPopover } from '../kinetic/ThemePickerPopover';

export interface TopHeaderProps {
  readonly searchInputRef: React.RefObject<HTMLInputElement | null>;
}

export const TopHeader: React.FC<TopHeaderProps> = ({ searchInputRef }) => {
  const t = useT();
  const viewMode = useDownloadStore((s) => s.viewMode);
  const theme = useDownloadStore((s) => s.theme);
  const searchQuery = useDownloadStore((s) => s.searchQuery);
  const globalSpeedBps = useDownloadStore((s) => s.globalSpeedBps);
  const globalSpeedLimitBps = useDownloadStore((s) => s.globalSpeedLimitBps);
  const btActiveCount = useDownloadStore((s) => s.btActiveCount);
  const btDownloadSpeedBps = useDownloadStore((s) => s.btDownloadSpeedBps);
  const btUploadSpeedBps = useDownloadStore((s) => s.btUploadSpeedBps);

  const setViewMode = useDownloadStore((s) => s.setViewMode);
  const setSearchQuery = useDownloadStore((s) => s.setSearchQuery);
  const setTheme = useDownloadStore((s) => s.setTheme);
  const openAddModal = useDownloadStore((s) => s.openAddModal);
  const pauseAll = useDownloadStore((s) => s.pauseAll);
  const resumeAll = useDownloadStore((s) => s.resumeAll);
  const setGlobalSpeedLimit = useDownloadStore((s) => s.setGlobalSpeedLimit);
  const setSettingsModalOpen = useDownloadStore((s) => s.setSettingsModalOpen);
  const setExtensionGuideOpen = useDownloadStore((s) => s.setExtensionGuideOpen);
  const setBundleModalOpen = useDownloadStore((s) => s.setBundleModalOpen);
  const setCloudSafetyOpen = useDownloadStore((s) => s.setCloudSafetyOpen);
  const setCommandPaletteOpen = useDownloadStore((s) => s.setCommandPaletteOpen);

  return (
    <header className="top-header" data-tauri-drag-region>
      <div className="toolbar-left">
        <button
          id="open-add-task-btn"
          type="button"
          className="btn btn-primary btn-capsule"
          onClick={() => openAddModal('', 'direct')}
        >
          <Plus size={15} /> {t('addDownload')}
        </button>

        <button
          id="open-add-media-btn"
          type="button"
          className="btn btn-capsule"
          onClick={() => openAddModal('', 'media')}
          title="下載 YouTube / B站 / TikTok / IG / X / HLS 串流影音"
        >
          <Video size={14} style={{ color: 'var(--accent-text)' }} />{' '}
          <span className="btn-label-compact">{t('addMedia')}</span>
        </button>

        <div className="segmented-switch" role="group" aria-label="全域佇列控制">
          <button
            type="button"
            className="segmented-btn"
            style={{ padding: '3px 8px' }}
            onClick={() => void resumeAll()}
            title={`${t('resumeAll')}：開始所有暫停任務`}
            aria-label={t('resumeAll')}
          >
            <Play size={13} />
          </button>
          <button
            type="button"
            className="segmented-btn"
            style={{ padding: '3px 8px' }}
            onClick={() => void pauseAll()}
            title={`${t('pauseAll')}：暫停所有進行中任務`}
            aria-label={t('pauseAll')}
          >
            <Pause size={13} />
          </button>
        </div>
      </div>

      <div className="toolbar-spotlight">
        <Search size={14} style={{ color: 'var(--text-muted)', flexShrink: 0 }} />
        <input
          ref={searchInputRef}
          id="task-search-input"
          type="text"
          placeholder="搜尋檔名、網域或語法 ext:mp4 status:error >100mb..."
          value={searchQuery}
          onChange={(e) => setSearchQuery(e.target.value)}
        />
        {searchQuery && (
          <button
            type="button"
            className="btn btn-icon btn-ghost"
            style={{ width: '20px', height: '20px' }}
            onClick={() => setSearchQuery('')}
            title="清除搜尋關鍵字"
            aria-label="清除搜尋"
          >
            <X size={12} />
          </button>
        )}
        <button
          id="open-command-palette-btn"
          type="button"
          className="kbd-chip"
          onClick={() => setCommandPaletteOpen(true)}
          title="全域指令盤與自然語言助理 (Ctrl+K / Cmd+K)"
        >
          <Command size={11} /> K
        </button>
      </div>

      <div className="toolbar-right">
        <div
          className="speed-meter-box kinetic-speed-pill num-tabular"
          title="全域穩態下載／上傳速度與全域限速切換"
        >
          <span
            className={`kinetic-live-dot ${globalSpeedBps + btDownloadSpeedBps > 0 ? 'live' : 'idle'}`}
          />
          <RollingSpeedValue
            speedBps={globalSpeedBps + btDownloadSpeedBps}
            prefix="↓ "
            className="speed-meter-value"
          />
          {(btUploadSpeedBps > 0 || btActiveCount > 0) && (
            <RollingSpeedValue
              speedBps={btUploadSpeedBps}
              prefix="↑ "
              className="speed-meter-upload"
            />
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

        <div className="segmented-switch" role="group" aria-label="主畫面檢視模式切換">
          <button
            id="switch-basic-view-btn"
            type="button"
            className={`segmented-btn ${viewMode === 'basic' ? 'active' : ''}`}
            onClick={() => setViewMode('basic')}
            title="基本卡片檢視"
          >
            <LayoutList size={13} />{' '}
            <span className="btn-label-compact">{t('viewCard')}</span>
          </button>
          <button
            id="switch-pro-view-btn"
            type="button"
            className={`segmented-btn ${viewMode === 'pro' ? 'active' : ''}`}
            onClick={() => setViewMode('pro')}
            title="IDM 專業表格檢視"
          >
            <Table2 size={13} />{' '}
            <span className="btn-label-compact">{t('viewTable')}</span>
          </button>
        </div>

        {!isTauriRuntime() && (
          <button
            id="open-download-bundle-btn"
            type="button"
            className="btn btn-primary btn-capsule"
            onClick={() => setBundleModalOpen(true)}
            title="下載 Windows 執行檔 (.exe)、完整可更新原始碼與 MD 總手冊"
          >
            <Download size={14} />{' '}
            <span className="btn-label-compact">下載軟體包</span>
          </button>
        )}

        <div className="icon-cluster">
          <button
            id="open-cloud-safety-btn"
            type="button"
            className="btn btn-icon"
            onClick={() => setCloudSafetyOpen(true)}
            title="安全規則：查看 Google Drive / Rclone 配額上限與建議線程數指南"
          >
            <ShieldCheck size={15} style={{ color: 'var(--accent-text)' }} />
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

          <ThemePickerPopover theme={theme} onSelectTheme={setTheme} />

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
      </div>
    </header>
  );
};
