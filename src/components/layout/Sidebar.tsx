import React, { useState } from 'react';
import {
  AlertCircle,
  AppWindow,
  Archive,
  BarChart3,
  Boxes,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  Disc,
  DownloadCloud,
  Eye,
  FileText,
  Film,
  FolderOpen,
  FolderSync,
  Layers,
  Magnet,
  Music,
  PauseCircle,
  ShieldCheck,
  Smartphone,
  UploadCloud,
  VolumeX,
  Zap,
} from 'lucide-react';
import type { Category } from '../../ipc/types';
import { useDownloadStore, type StatusFilter } from '../../stores/useDownloadStore';
import { formatSpeed } from '../../utils/format';
import { useT } from '../../utils/i18n';

export interface SidebarProps {}

export const Sidebar: React.FC<SidebarProps> = () => {
  const t = useT();
  const connected = useDownloadStore((s) => s.connected);
  const platform = useDownloadStore((s) => s.platform);
  const fullscreenQuietActive = useDownloadStore((s) => s.fullscreenQuietActive);
  const tasks = useDownloadStore((s) => s.tasks);
  const uploadRecords = useDownloadStore((s) => s.uploadRecords);
  const statusFilter = useDownloadStore((s) => s.statusFilter);
  const categoryFilter = useDownloadStore((s) => s.categoryFilter);
  const activeTaskCount = useDownloadStore((s) => s.activeTaskCount);
  const activeWorkerCount = useDownloadStore((s) => s.activeWorkerCount);
  const hostPoolActive = useDownloadStore((s) => s.hostPoolActive);
  const settings = useDownloadStore((s) => s.settings);
  const btActiveCount = useDownloadStore((s) => s.btActiveCount);
  const btDownloadSpeedBps = useDownloadStore((s) => s.btDownloadSpeedBps);
  const btUploadSpeedBps = useDownloadStore((s) => s.btUploadSpeedBps);
  const cloudTransfers = useDownloadStore((s) => s.cloudTransfers);

  const setStatusFilter = useDownloadStore((s) => s.setStatusFilter);
  const setCategoryFilter = useDownloadStore((s) => s.setCategoryFilter);
  const openBtModal = useDownloadStore((s) => s.openBtModal);
  const setCloudExplorerOpen = useDownloadStore((s) => s.setCloudExplorerOpen);
  const setCloudWatchModalOpen = useDownloadStore((s) => s.setCloudWatchModalOpen);
  const openModelHub = useDownloadStore((s) => s.openModelHub);
  const setRemoteControlModalOpen = useDownloadStore((s) => s.setRemoteControlModalOpen);
  const setStatsModalOpen = useDownloadStore((s) => s.setStatsModalOpen);

  const [categoriesOpen, setCategoriesOpen] = useState(true);

  const counts = {
    all: tasks.length,
    active: tasks.filter(
      (task) =>
        task.status === 'downloading' ||
        task.status === 'probing' ||
        task.status === 'verifying' ||
        task.status === 'queued',
    ).length,
    paused: tasks.filter((task) => task.status === 'paused').length,
    completed: tasks.filter((task) => task.status === 'completed').length,
    error: tasks.filter((task) => task.status === 'error').length,
  };

  const statusItems: { id: StatusFilter; label: string; icon: React.ReactNode; count: number }[] = [
    { id: 'all', label: t('allTasks'), icon: <Layers size={15} />, count: counts.all },
    { id: 'active', label: t('activeTasks'), icon: <DownloadCloud size={15} />, count: counts.active },
    { id: 'paused', label: t('pausedTasks'), icon: <PauseCircle size={15} />, count: counts.paused },
    { id: 'completed', label: t('completedTasks'), icon: <CheckCircle2 size={15} />, count: counts.completed },
    { id: 'error', label: t('errorTasks'), icon: <AlertCircle size={15} />, count: counts.error },
    { id: 'uploads', label: '上傳紀錄', icon: <UploadCloud size={15} />, count: uploadRecords.length },
  ];

  const categoryItems: { id: Category | 'all'; label: string; icon: React.ReactNode }[] = [
    { id: 'all', label: t('allCategories'), icon: <FolderOpen size={15} /> },
    { id: 'archive', label: t('catArchive'), icon: <Archive size={15} /> },
    { id: 'video', label: t('catVideo'), icon: <Film size={15} /> },
    { id: 'application', label: t('catApp'), icon: <AppWindow size={15} /> },
    { id: 'diskImage', label: t('catDisk'), icon: <Disc size={15} /> },
    { id: 'document', label: t('catDoc'), icon: <FileText size={15} /> },
    { id: 'audio', label: t('catAudio'), icon: <Music size={15} /> },
  ];

  const activeCloudTransferCount = cloudTransfers.filter(
    (ct) => ct.status === 'transferring' || ct.status === 'queued',
  ).length;
  const hostEntries = Object.entries(hostPoolActive);
  const workerPct = Math.min(100, Math.round((activeWorkerCount / 64) * 100));

  return (
    <aside className="sidebar">
      <div className="sidebar-brand">
        <div className="brand-cluster">
          <div className="brand-logo">
            <Zap size={17} />
          </div>
          <div style={{ minWidth: 0, flex: 1 }}>
            <h1 className="brand-title">
              <span>FluxGet</span>
              <span className="mac-version-pill">v1.0.0</span>
            </h1>
            <div className="brand-sub">
              <span className={`status-dot ${connected ? '' : 'offline'}`} />
              <span>{connected ? 'Rust 核心連線中' : '連線中...'}</span>
              {platform && <span>· Win11 / Win10</span>}
            </div>
          </div>
        </div>
        {fullscreenQuietActive && (
          <div style={{ marginTop: '6px' }}>
            <span
              className="badge badge-warning"
              style={{ fontSize: '10px', padding: '1px 7px' }}
              title="偵測到全螢幕遊戲／簡報，已自動靜音並限速"
            >
              <VolumeX size={10} /> 全螢幕勿擾中
            </span>
          </div>
        )}
      </div>

      <div className="sidebar-scroll">
        <div className="nav-group">
          <div className="nav-group-header">
            <span className="nav-group-label">{t('queueStatus')}</span>
          </div>
          {statusItems.map((item) => (
            <button
              key={item.id}
              type="button"
              className={`nav-item ${statusFilter === item.id ? 'active' : ''}`}
              onClick={() => setStatusFilter(item.id)}
            >
              <span className="nav-item-left">
                {item.icon}
                <span>{item.label}</span>
              </span>
              <span className="nav-badge num-tabular">{item.count}</span>
            </button>
          ))}
        </div>

        <div className="nav-group">
          <div className="nav-group-header">
            <span className="nav-group-label">自動分類資料夾</span>
            <button
              type="button"
              className="nav-collapse-btn"
              onClick={() => setCategoriesOpen((prev) => !prev)}
              title={categoriesOpen ? '摺疊分類資料夾' : '展開分類資料夾'}
              aria-expanded={categoriesOpen}
            >
              {categoriesOpen ? <ChevronDown size={13} /> : <ChevronRight size={13} />}
            </button>
          </div>
          {categoriesOpen &&
            categoryItems.map((cat) => {
              const cCount =
                cat.id === 'all'
                  ? tasks.length
                  : tasks.filter((task) => task.category === cat.id).length;
              return (
                <button
                  key={cat.id}
                  type="button"
                  className={`nav-item ${categoryFilter === cat.id ? 'active' : ''}`}
                  onClick={() => setCategoryFilter(cat.id)}
                >
                  <span className="nav-item-left">
                    {cat.icon}
                    <span>{cat.label}</span>
                  </span>
                  {cCount > 0 && <span className="nav-badge num-tabular">{cCount}</span>}
                </button>
              );
            })}
        </div>

        <div className="nav-group" style={{ marginBottom: '4px' }}>
          <div className="nav-group-header">
            <span className="nav-group-label">整合工具與雲端</span>
          </div>

          <button
            id="open-bt-btn"
            type="button"
            className="nav-item"
            onClick={() => openBtModal('')}
            title={
              btActiveCount > 0
                ? `BT 引擎運作中 (${btActiveCount} 項) · ↓ ${formatSpeed(btDownloadSpeedBps)} · ↑ ${formatSpeed(btUploadSpeedBps)}`
                : 'BT 種子 / 磁力連結高速下載引擎（支援挑檔與做種控制）'
            }
          >
            <span className="nav-item-left">
              <Magnet size={15} style={{ color: 'var(--status-bt)' }} />
              <span>BT 磁力引擎</span>
            </span>
            {btActiveCount > 0 && (
              <span className="nav-badge nav-badge-bt num-tabular">{btActiveCount}</span>
            )}
          </button>

          <button
            id="open-cloud-explorer-btn"
            type="button"
            className="nav-item"
            onClick={() => setCloudExplorerOpen(true)}
            title="統一雲端與儲存空間總管（整合 Google Drive / WebDAV NAS / SMB / 本機上傳 / 雲對雲串流 / 帳號伺服器管理）"
          >
            <span className="nav-item-left">
              <FolderSync size={15} style={{ color: 'var(--accent-primary)' }} />
              <span>雲端總管</span>
            </span>
            {activeCloudTransferCount > 0 && (
              <span className="nav-badge nav-badge-live num-tabular">
                {activeCloudTransferCount}
              </span>
            )}
          </button>

          <button
            id="open-cloud-watch-btn"
            type="button"
            className="nav-item"
            onClick={() => setCloudWatchModalOpen(true)}
            title="雲端自動監看資料夾 (定期掃描 Google Drive / WebDAV 並自動下載新檔案)"
          >
            <span className="nav-item-left">
              <Eye size={15} style={{ color: 'var(--accent-primary)' }} />
              <span>雲端監看</span>
            </span>
          </button>

          <button
            id="open-model-hub-btn"
            type="button"
            className="nav-item"
            onClick={() => openModelHub('')}
            title="AI Model Hub & GitHub Releases 智慧下載器 (HuggingFace GGUF / SHA-256)"
          >
            <span className="nav-item-left">
              <Boxes size={15} style={{ color: 'var(--accent-primary)' }} />
              <span>Model Hub</span>
            </span>
          </button>

          <button
            id="open-remote-control-btn"
            type="button"
            className="nav-item"
            onClick={() => setRemoteControlModalOpen(true)}
            title="遠端遙控與 AI MCP 生態 (區網 QR 手機遙控 / Telegram Bot / 內建 MCP Server)"
          >
            <span className="nav-item-left">
              <Smartphone size={15} style={{ color: 'var(--accent-primary)' }} />
              <span>遠端 / MCP</span>
            </span>
          </button>

          <button
            id="open-stats-btn"
            type="button"
            className="nav-item"
            onClick={() => setStatsModalOpen(true)}
            title="歷史頻寬統計儀表板 & 清單匯入匯出 (.txt / .json)"
          >
            <span className="nav-item-left">
              <BarChart3 size={15} />
              <span>頻寬統計</span>
            </span>
          </button>
        </div>
      </div>

      <div className="engine-health-box num-tabular">
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: '6px',
            fontWeight: 600,
            color: 'var(--text-primary)',
          }}
        >
          <ShieldCheck size={14} style={{ color: 'var(--status-success)' }} />
          <span>防封鎖引擎即時指標</span>
        </div>
        <div className="engine-health-row">
          <span>執行中任務</span>
          <strong>{activeTaskCount}</strong>
        </div>
        <div className="engine-health-row">
          <span>總併發 HTTP 線程</span>
          <strong style={{ color: 'var(--accent-text)' }}>{activeWorkerCount} / 64</strong>
        </div>
        <div className="engine-health-row">
          <span>單網域防護上限</span>
          <span>{settings?.perHostConnectionCap ?? 24} 條/網域</span>
        </div>
        <div className="engine-util-track" title={`HTTP 併發使用率 ${workerPct}%`}>
          <div className="engine-util-fill" style={{ width: `${workerPct}%` }} />
        </div>
        {hostEntries.length > 0 && (
          <div style={{ borderTop: '1px solid var(--border-subtle)', paddingTop: '5px', marginTop: '2px' }}>
            {hostEntries.slice(0, 2).map(([host, cnt]) => (
              <div key={host} className="engine-health-row" style={{ fontSize: '11px' }}>
                <span
                  style={{
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                    whiteSpace: 'nowrap',
                    maxWidth: '125px',
                  }}
                >
                  {host}
                </span>
                <span className="mono">{cnt} 線</span>
              </div>
            ))}
          </div>
        )}
      </div>
    </aside>
  );
};
