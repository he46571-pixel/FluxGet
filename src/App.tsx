import { lazy, Suspense, useEffect, useMemo, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import {
  CheckSquare,
  Layers,
  Magnet,
  Pause,
  Play,
  Power,
  Search,
  Trash2,
  X,
} from 'lucide-react';
import { fluxClient, isMagnetOrTorrentUrl, isMediaPlatformUrl, isTauriRuntime } from './ipc/client';
import { detectLinkSource } from './utils/linkDetector';
import { btSnapshotToDownloadTask } from './utils/unifiedTasks';
import { useDownloadStore, type PostCompleteAction } from './stores/useDownloadStore';
import { TopHeader } from './components/layout/TopHeader';
import { Sidebar } from './components/layout/Sidebar';
import { BasicCardListView } from './components/views/BasicCardListView';
import { ProDataTableView } from './components/views/ProDataTableView';
import { UploadHistoryView } from './components/views/UploadHistoryView';
import { TaskInspectorPanel } from './components/inspector/TaskInspectorPanel';
import { TaskContextMenu } from './components/common/TaskContextMenu';
import { DeleteConfirmModal } from './components/modals/DeleteConfirmModal';
import { RefreshUrlModal } from './components/modals/RefreshUrlModal';

// P-06: Code-split heavy modals on demand to reduce startup JS parse & memory
const AddTaskModal = lazy(() =>
  import('./components/modals/AddTaskModal').then((m) => ({ default: m.AddTaskModal })),
);
const SettingsModal = lazy(() =>
  import('./components/modals/SettingsModal').then((m) => ({ default: m.SettingsModal })),
);
const ExtensionGuideModal = lazy(() =>
  import('./components/modals/ExtensionGuideModal').then((m) => ({ default: m.ExtensionGuideModal })),
);
const DownloadBundleModal = lazy(() =>
  import('./components/modals/DownloadBundleModal').then((m) => ({ default: m.DownloadBundleModal })),
);
const GoogleDriveModal = lazy(() =>
  import('./components/modals/GoogleDriveModal').then((m) => ({ default: m.GoogleDriveModal })),
);
const WebDavModal = lazy(() =>
  import('./components/modals/WebDavModal').then((m) => ({ default: m.WebDavModal })),
);
const CloudSafetyModal = lazy(() =>
  import('./components/modals/CloudSafetyModal').then((m) => ({ default: m.CloudSafetyModal })),
);
const StatsModal = lazy(() =>
  import('./components/modals/StatsModal').then((m) => ({ default: m.StatsModal })),
);
const BtManagerModal = lazy(() =>
  import('./components/modals/BtManagerModal').then((m) => ({ default: m.BtManagerModal })),
);
const CloudExplorerModal = lazy(() =>
  import('./components/modals/CloudExplorerModal').then((m) => ({ default: m.CloudExplorerModal })),
);
const ArchivePreviewModal = lazy(() =>
  import('./components/modals/ArchivePreviewModal').then((m) => ({ default: m.ArchivePreviewModal })),
);
const ModelHubModal = lazy(() =>
  import('./components/modals/ModelHubModal').then((m) => ({ default: m.ModelHubModal })),
);
const AiDoctorModal = lazy(() =>
  import('./components/modals/AiDoctorModal').then((m) => ({ default: m.AiDoctorModal })),
);
const CommandPaletteModal = lazy(() =>
  import('./components/modals/CommandPaletteModal').then((m) => ({
    default: m.CommandPaletteModal,
  })),
);
const CloudWatchModal = lazy(() =>
  import('./components/modals/CloudWatchModal').then((m) => ({
    default: m.CloudWatchModal,
  })),
);
const RemoteControlModal = lazy(() =>
  import('./components/modals/RemoteControlModal').then((m) => ({
    default: m.RemoteControlModal,
  })),
);

function isDownloadableClipboardText(text: string): boolean {
  const trimmed = text.trim();
  if (trimmed.includes('\n') || trimmed.length > 2000) {
    return false;
  }
  if (isMagnetOrTorrentUrl(trimmed)) return true;
  if (!trimmed.startsWith('http://') && !trimmed.startsWith('https://')) {
    return false;
  }
  if (isMediaPlatformUrl(trimmed)) return true;
  const detected = detectLinkSource(trimmed);
  if (detected && (detected.route === 'gdrive' || detected.route === 'cloud')) {
    return true;
  }
  return /\.(zip|7z|rar|tar|gz|xz|exe|msi|iso|img|mp4|mkv|webm|mp3|flac|pdf|apk)(\?|$)/i.test(
    trimmed,
  );
}

export function App() {
  const initialize = useDownloadStore((s) => s.initialize);
  const tasks = useDownloadStore((s) => s.tasks);
  const btTasks = useDownloadStore((s) => s.btTasks);
  const settings = useDownloadStore((s) => s.settings);
  const viewMode = useDownloadStore((s) => s.viewMode);
  const statusFilter = useDownloadStore((s) => s.statusFilter);
  const categoryFilter = useDownloadStore((s) => s.categoryFilter);
  const searchQuery = useDownloadStore((s) => s.searchQuery);
  const selectedIds = useDownloadStore((s) => s.selectedIds);
  const postCompleteAction = useDownloadStore((s) => s.postCompleteAction);
  const addModalOpen = useDownloadStore((s) => s.addModalOpen);
  const settingsModalOpen = useDownloadStore((s) => s.settingsModalOpen);
  const extensionGuideOpen = useDownloadStore((s) => s.extensionGuideOpen);
  const bundleModalOpen = useDownloadStore((s) => s.bundleModalOpen);
  const googleDriveOpen = useDownloadStore((s) => s.googleDriveOpen);
  const setGoogleDriveOpen = useDownloadStore((s) => s.setGoogleDriveOpen);
  const webdavOpen = useDownloadStore((s) => s.webdavOpen);
  const setWebdavOpen = useDownloadStore((s) => s.setWebdavOpen);
  const cloudExplorerOpen = useDownloadStore((s) => s.cloudExplorerOpen);
  const setCloudExplorerOpen = useDownloadStore((s) => s.setCloudExplorerOpen);
  const cloudSafetyOpen = useDownloadStore((s) => s.cloudSafetyOpen);
  const setCloudSafetyOpen = useDownloadStore((s) => s.setCloudSafetyOpen);
  const statsModalOpen = useDownloadStore((s) => s.statsModalOpen);
  const setStatsModalOpen = useDownloadStore((s) => s.setStatsModalOpen);
  const btModalOpen = useDownloadStore((s) => s.btModalOpen);
  const btPresetSource = useDownloadStore((s) => s.btPresetSource);
  const btPresetTorrentFile = useDownloadStore((s) => s.btPresetTorrentFile);
  const openBtModal = useDownloadStore((s) => s.openBtModal);
  const closeBtModal = useDownloadStore((s) => s.closeBtModal);
  const showToast = useDownloadStore((s) => s.showToast);
  const toast = useDownloadStore((s) => s.toast);

  const setSearchQuery = useDownloadStore((s) => s.setSearchQuery);
  const openAddModal = useDownloadStore((s) => s.openAddModal);
  const selectAllFiltered = useDownloadStore((s) => s.selectAllFiltered);
  const clearSelection = useDownloadStore((s) => s.clearSelection);
  const batchPause = useDownloadStore((s) => s.batchPause);
  const batchResume = useDownloadStore((s) => s.batchResume);
  const openDeleteConfirm = useDownloadStore((s) => s.openDeleteConfirm);
  const setPostCompleteAction = useDownloadStore((s) => s.setPostCompleteAction);
  const closeContextMenu = useDownloadStore((s) => s.closeContextMenu);
  const setCommandPaletteOpen = useDownloadStore((s) => s.setCommandPaletteOpen);

  const searchInputRef = useRef<HTMLInputElement | null>(null);
  const lastOfferedClipboardRef = useRef<string>('');
  const [isDraggingOver, setIsDraggingOver] = useState(false);

  useEffect(() => {
    const cleanup = initialize();
    return cleanup;
  }, [initialize]);

  // Tauri v2 OS file drag-drop + double-click .torrent association handler
  useEffect(() => {
    if (!isTauriRuntime()) return;
    let disposed = false;
    let unlistenDrop: (() => void) | null = null;
    let unlistenOpenTorrent: (() => void) | null = null;

    const handleOpenTorrentPath = async (filePath: string) => {
      try {
        const data = await fluxClient.readTorrentFileBase64(filePath);
        if (!disposed) {
          openBtModal('', data);
        }
      } catch (err) {
        if (!disposed) {
          showToast(`無法讀取種子檔：${String(err)}`, 'error');
        }
      }
    };

    void fluxClient
      .takePendingTorrentFile()
      .then((pendingPath) => {
        if (pendingPath && !disposed) {
          void handleOpenTorrentPath(pendingPath);
        }
      })
      .catch(() => {});

    void listen<string>('fluxget://open-torrent-file', (ev) => {
      if (ev.payload && !disposed) {
        void handleOpenTorrentPath(ev.payload);
      }
    }).then((fn) => {
      unlistenOpenTorrent = fn;
    });

    void getCurrentWebview()
      .onDragDropEvent(async (event) => {
        if (disposed) return;
        const t = event.payload.type;
        if (t === 'enter' || t === 'over') {
          setIsDraggingOver(true);
          return;
        }
        setIsDraggingOver(false);
        if (t !== 'drop') return;

        const paths = event.payload.paths || [];
        if (paths.length === 0) return;
        const torrentPaths = paths.filter((p) => p.toLowerCase().endsWith('.torrent'));
        if (torrentPaths.length === 1) {
          await handleOpenTorrentPath(torrentPaths[0]);
        } else if (torrentPaths.length > 1) {
          let added = 0;
          for (const tp of torrentPaths) {
            try {
              const data = await fluxClient.readTorrentFileBase64(tp);
              await fluxClient.btAdd({
                source: '',
                torrentBase64: data.base64,
                startImmediately: true,
              });
              added++;
            } catch {
              // continue remaining
            }
          }
          showToast(`已批次加入 ${added} 個 BT 種子下載任務`, added > 0 ? 'success' : 'error');
        } else {
          showToast('偵測到一般檔案，若需快速上傳雲端請使用左側「WebDAV / Google Drive」面板！', 'info');
        }
      })
      .then((fn) => {
        unlistenDrop = fn;
      });

    return () => {
      disposed = true;
      if (unlistenDrop) unlistenDrop();
      if (unlistenOpenTorrent) unlistenOpenTorrent();
    };
  }, [openBtModal, showToast]);

  // Global keyboard shortcuts (Ctrl+F, Ctrl+V smart URL open, Escape)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        closeContextMenu();
        return;
      }

      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setCommandPaletteOpen(true);
        return;
      }

      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'f') {
        e.preventDefault();
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
        return;
      }

      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'v') {
        const tag = (document.activeElement?.tagName || '').toUpperCase();
        if (tag === 'INPUT' || tag === 'TEXTAREA' || addModalOpen || settingsModalOpen || btModalOpen) {
          return;
        }
        void navigator.clipboard
          ?.readText()
          .then((text) => {
            const trimmed = (text || '').trim();
            const detected = detectLinkSource(trimmed);
            if (isMagnetOrTorrentUrl(trimmed)) {
              lastOfferedClipboardRef.current = trimmed;
              openBtModal(trimmed);
              if (detected) showToast(`已辨識來源：${detected.icon} ${detected.label}`, 'info');
            } else if (trimmed.startsWith('http://') || trimmed.startsWith('https://')) {
              lastOfferedClipboardRef.current = trimmed;
              openAddModal(trimmed, isMediaPlatformUrl(trimmed) ? 'media' : 'direct');
              if (detected) showToast(`已辨識來源：${detected.icon} ${detected.label}`, 'info');
            }
          })
          .catch(() => {});
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [addModalOpen, settingsModalOpen, btModalOpen, openAddModal, openBtModal, closeContextMenu]);

  // Clipboard URL monitoring on window focus (deduplicated)
  useEffect(() => {
    if (!settings?.clipboardMonitor) return;
    const onFocus = () => {
      if (addModalOpen || settingsModalOpen || btModalOpen) return;
      void navigator.clipboard
        ?.readText()
        .then((text) => {
          const trimmed = (text || '').trim();
          if (
            trimmed &&
            trimmed !== lastOfferedClipboardRef.current &&
            isDownloadableClipboardText(trimmed)
          ) {
            lastOfferedClipboardRef.current = trimmed;
            if (isMagnetOrTorrentUrl(trimmed)) {
              openBtModal(trimmed);
            } else {
              openAddModal(trimmed, isMediaPlatformUrl(trimmed) ? 'media' : 'direct');
            }
          }
        })
        .catch(() => {});
    };

    window.addEventListener('focus', onFocus);
    return () => window.removeEventListener('focus', onFocus);
  }, [settings?.clipboardMonitor, addModalOpen, settingsModalOpen, btModalOpen, openAddModal, openBtModal]);

  const unifiedTasks = useMemo(
    () => [...btTasks.map(btSnapshotToDownloadTask), ...tasks],
    [btTasks, tasks],
  );

  const filteredTasks = useMemo(() => {
    const tokens = searchQuery
      .trim()
      .toLowerCase()
      .split(/\s+/)
      .filter(Boolean);
    return unifiedTasks.filter((t) => {
      if (statusFilter === 'active') {
        if (
          t.status !== 'downloading' &&
          t.status !== 'probing' &&
          t.status !== 'verifying' &&
          t.status !== 'queued'
        ) {
          return false;
        }
      } else if (statusFilter === 'paused' && t.status !== 'paused') {
        return false;
      } else if (statusFilter === 'completed' && t.status !== 'completed') {
        return false;
      } else if (statusFilter === 'error' && t.status !== 'error') {
        return false;
      }

      if (categoryFilter !== 'all' && t.category !== categoryFilter) {
        return false;
      }

      for (const tok of tokens) {
        if (tok.startsWith('ext:')) {
          const want = tok.slice(4).replace(/^\./, '');
          if (want && !t.filename.toLowerCase().endsWith(`.${want}`)) return false;
        } else if (tok.startsWith('status:')) {
          const want = tok.slice(7);
          if (want && t.status !== want) return false;
        } else if (/^[<>]\d+(kb|mb|gb)?$/.test(tok)) {
          const op = tok[0];
          const m = tok.slice(1).match(/^(\d+)(kb|mb|gb)?$/);
          if (m) {
            const mult =
              m[2] === 'gb'
                ? 1024 ** 3
                : m[2] === 'mb'
                  ? 1024 ** 2
                  : m[2] === 'kb'
                    ? 1024
                    : 1;
            const threshold = Number(m[1]) * mult;
            const sz = t.totalBytes || t.downloadedBytes;
            if (op === '>' && !(sz > threshold)) return false;
            if (op === '<' && !(sz < threshold)) return false;
          }
        } else {
          const hit =
            t.filename.toLowerCase().includes(tok) ||
            t.domain.toLowerCase().includes(tok) ||
            t.url.toLowerCase().includes(tok) ||
            (t.errorMessage?.toLowerCase().includes(tok) ?? false);
          if (!hit) return false;
        }
      }

      return true;
    });
  }, [unifiedTasks, statusFilter, categoryFilter, searchQuery]);

  const errorTaskIds = useMemo(
    () => tasks.filter((t) => t.status === 'error').map((t) => t.id),
    [tasks],
  );

  const filteredIds = useMemo(() => filteredTasks.map((t) => t.id), [filteredTasks]);

  return (
    <div className="app-shell">
      <TopHeader />

      <div className="workspace-body">
        <Sidebar />

        <main className="content-column">
          <div className="sub-filter-bar">
            <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
              <div className="search-box">
                <Search size={14} style={{ color: 'var(--text-muted)', flexShrink: 0 }} />
                <input
                  ref={searchInputRef}
                  id="task-search-input"
                  type="text"
                  placeholder="搜尋檔名 / 網域 / 語法 ext:mp4 status:error >100mb (Ctrl+F)..."
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                />
              </div>

              {errorTaskIds.length > 0 && (
                <button
                  type="button"
                  className="btn btn-danger-soft"
                  style={{ height: '30px', padding: '0 10px', fontSize: '12px' }}
                  onClick={() => void batchResume(errorTaskIds)}
                  title="一鍵重新啟動所有失敗的下載任務"
                >
                  <Play size={13} /> 重試失敗 ({errorTaskIds.length})
                </button>
              )}

              {filteredTasks.length > 0 && (
                <button
                  type="button"
                  className="btn"
                  style={{ height: '30px', padding: '0 10px', fontSize: '12px' }}
                  onClick={() => selectAllFiltered(filteredIds)}
                  title="全選 / 取消全選目前顯示的任務"
                >
                  <CheckSquare size={13} />{' '}
                  {filteredIds.every((id) => selectedIds.includes(id)) ? '取消全選' : '全選'}
                </button>
              )}
            </div>

            <div className="batch-action-bar">
              {selectedIds.length > 0 && (
                <>
                  <span className="badge badge-accent num-tabular">
                    已選 {selectedIds.length} 項
                  </span>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '28px', padding: '0 9px', fontSize: '12px' }}
                    onClick={() => void batchResume(selectedIds)}
                  >
                    <Play size={12} /> 批次繼續
                  </button>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '28px', padding: '0 9px', fontSize: '12px' }}
                    onClick={() => void batchPause(selectedIds)}
                  >
                    <Pause size={12} /> 批次暫停
                  </button>
                  <button
                    type="button"
                    className="btn btn-danger-soft"
                    style={{ height: '28px', padding: '0 9px', fontSize: '12px' }}
                    onClick={() => openDeleteConfirm(selectedIds)}
                  >
                    <Trash2 size={12} /> 批次刪除
                  </button>
                  <button
                    type="button"
                    className="btn btn-icon btn-ghost"
                    style={{ width: '26px', height: '26px' }}
                    onClick={clearSelection}
                    title="清除選取"
                  >
                    <X size={13} />
                  </button>
                </>
              )}

              <button
                type="button"
                className="btn"
                style={{ height: '30px', padding: '0 10px', fontSize: '12px' }}
                onClick={() => openAddModal('', 'batch')}
                title="一次貼上多行網址或數字範圍批次下載"
              >
                <Layers size={13} /> 批次匯入
              </button>

              <div
                className="speed-meter-box"
                style={{ height: '30px', padding: '0 8px', gap: '5px' }}
                title="全部佇列下載完成後自動執行的動作"
              >
                <Power size={13} style={{ color: postCompleteAction === 'none' ? 'var(--text-muted)' : 'var(--status-warning)' }} />
                <select
                  aria-label="完成後動作"
                  value={postCompleteAction}
                  onChange={(e) => setPostCompleteAction(e.target.value as PostCompleteAction)}
                  style={{
                    border: 'none',
                    background: 'transparent',
                    color: 'var(--text-secondary)',
                    fontSize: '11.5px',
                    cursor: 'pointer',
                    outline: 'none',
                  }}
                >
                  <option value="none">完成後無動作</option>
                  <option value="sleep">完成後自動休眠</option>
                  <option value="shutdown">完成後自動關機</option>
                </select>
              </div>
            </div>
          </div>

          <div className="list-viewport">
            {statusFilter === 'uploads' ? (
              <UploadHistoryView />
            ) : viewMode === 'basic' ? (
              <BasicCardListView tasks={filteredTasks} />
            ) : (
              <ProDataTableView tasks={filteredTasks} />
            )}
          </div>

          <TaskInspectorPanel />
        </main>
      </div>

      <TaskContextMenu />
      <DeleteConfirmModal />
      <RefreshUrlModal />
      <Suspense fallback={null}>
        {addModalOpen && <AddTaskModal />}
        {settingsModalOpen && <SettingsModal />}
        {extensionGuideOpen && <ExtensionGuideModal />}
        {bundleModalOpen && <DownloadBundleModal />}
        {googleDriveOpen && (
          <GoogleDriveModal open={googleDriveOpen} onClose={() => setGoogleDriveOpen(false)} />
        )}
        {webdavOpen && (
          <WebDavModal open={webdavOpen} onClose={() => setWebdavOpen(false)} />
        )}
        {cloudExplorerOpen && (
          <CloudExplorerModal open={cloudExplorerOpen} onClose={() => setCloudExplorerOpen(false)} />
        )}
        <ArchivePreviewModal />
        <ModelHubModal />
        <AiDoctorModal />
        <CommandPaletteModal />
        <CloudWatchModal />
        <RemoteControlModal />
        {cloudSafetyOpen && (
          <CloudSafetyModal open={cloudSafetyOpen} onClose={() => setCloudSafetyOpen(false)} />
        )}
        {statsModalOpen && (
          <StatsModal open={statsModalOpen} onClose={() => setStatsModalOpen(false)} />
        )}
        {btModalOpen && (
          <BtManagerModal
            open={btModalOpen}
            presetSource={btPresetSource}
            presetTorrentFile={btPresetTorrentFile}
            onClose={closeBtModal}
          />
        )}
      </Suspense>
      {isDraggingOver && (
        <div
          style={{
            position: 'fixed',
            inset: 0,
            zIndex: 10000,
            background: 'rgba(15, 23, 42, 0.72)',
            backdropFilter: 'blur(8px)',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            pointerEvents: 'none',
          }}
        >
          <div
            style={{
              padding: '28px 40px',
              borderRadius: '16px',
              border: '2px dashed var(--accent)',
              background: 'var(--bg-surface-elevated)',
              display: 'flex',
              flexDirection: 'column',
              alignItems: 'center',
              gap: '10px',
              boxShadow: 'var(--shadow-lg)',
            }}
          >
            <Magnet size={36} style={{ color: 'var(--accent-text)' }} />
            <div style={{ fontSize: '16px', fontWeight: 700 }}>放開滑鼠以加入 BT 種子 (.torrent)</div>
            <div style={{ fontSize: '12.5px', color: 'var(--text-secondary)' }}>
              單一種子將開啟挑檔視窗；多個種子將自動批次加入下載佇列
            </div>
          </div>
        </div>
      )}
      {toast && (
        <div
          style={{
            position: 'fixed',
            bottom: '18px',
            right: '18px',
            zIndex: 9999,
            maxWidth: '420px',
            padding: '10px 14px',
            borderRadius: '10px',
            fontSize: '12.5px',
            fontWeight: 500,
            boxShadow: 'var(--shadow-lg)',
            backdropFilter: 'blur(20px)',
            background:
              toast.kind === 'error'
                ? 'var(--status-danger)'
                : toast.kind === 'success'
                  ? 'var(--status-success)'
                  : 'var(--bg-surface-elevated)',
            color: toast.kind === 'info' ? 'var(--text-primary)' : '#ffffff',
            border: '1px solid var(--border-strong)',
          }}
        >
          {toast.text}
        </div>
      )}
    </div>
  );
}

export default App;
