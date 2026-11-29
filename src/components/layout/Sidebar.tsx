import React from 'react';
import {
  AlertCircle,
  AppWindow,
  Archive,
  CheckCircle2,
  Disc,
  DownloadCloud,
  FileText,
  Film,
  FolderOpen,
  Layers,
  Music,
  PauseCircle,
  ShieldCheck,
  UploadCloud,
} from 'lucide-react';
import type { Category } from '../../ipc/types';
import { useDownloadStore, type StatusFilter } from '../../stores/useDownloadStore';
import { useT } from '../../utils/i18n';

export const Sidebar: React.FC = () => {
  const t = useT();
  const tasks = useDownloadStore((s) => s.tasks);
  const uploadRecords = useDownloadStore((s) => s.uploadRecords);
  const statusFilter = useDownloadStore((s) => s.statusFilter);
  const categoryFilter = useDownloadStore((s) => s.categoryFilter);
  const activeTaskCount = useDownloadStore((s) => s.activeTaskCount);
  const activeWorkerCount = useDownloadStore((s) => s.activeWorkerCount);
  const hostPoolActive = useDownloadStore((s) => s.hostPoolActive);
  const settings = useDownloadStore((s) => s.settings);
  const setStatusFilter = useDownloadStore((s) => s.setStatusFilter);
  const setCategoryFilter = useDownloadStore((s) => s.setCategoryFilter);

  const counts = {
    all: tasks.length,
    active: tasks.filter(
      (t) =>
        t.status === 'downloading' ||
        t.status === 'probing' ||
        t.status === 'verifying' ||
        t.status === 'queued',
    ).length,
    paused: tasks.filter((t) => t.status === 'paused').length,
    completed: tasks.filter((t) => t.status === 'completed').length,
    error: tasks.filter((t) => t.status === 'error').length,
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

  const hostEntries = Object.entries(hostPoolActive);

  return (
    <aside className="sidebar">
      <div>
        <div className="nav-group">
          <div className="nav-group-label">{t('queueStatus')}</div>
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
          <div className="nav-group-label">自動分類資料夾</div>
          {categoryItems.map((cat) => {
            const cCount =
              cat.id === 'all'
                ? tasks.length
                : tasks.filter((t) => t.category === cat.id).length;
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
