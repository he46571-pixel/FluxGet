import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  Archive,
  ArrowRightLeft,
  ArrowUp,
  CheckSquare,
  Cloud,
  Download,
  ExternalLink,
  File as FileIcon,
  FileText,
  Folder,
  FolderOpen,
  HardDrive,
  Loader2,
  Maximize2,
  Minimize2,
  PanelLeftClose,
  PanelLeftOpen,
  RefreshCw,
  Server,
  Settings2,
  ShieldCheck,
  Trash2,
  UploadCloud,
  X,
} from 'lucide-react';
import { useRemoteBrowser } from '../../hooks/useRemoteBrowser';
import { fluxClient, isTauriRuntime } from '../../ipc/client';
import type {
  CloudExplorerTarget,
  CloudTransferEndpoint,
  RemoteBrowseItem,
} from '../../ipc/types';
import {
  type CloudExplorerTab,
  useDownloadStore,
} from '../../stores/useDownloadStore';
import { formatBytes, formatSpeed } from '../../utils/format';
import { CloudFolderPicker } from '../common/CloudFolderPicker';
import { RemoteSortSearchBar } from '../common/RemoteSortSearchBar';
import { CloudAccountsTab } from './cloud-explorer/CloudAccountsTab';
import { CloudUploadTab } from './cloud-explorer/CloudUploadTab';

export interface CloudExplorerModalProps {
  readonly open: boolean;
  readonly onClose: () => void;
  readonly standalone?: boolean;
}

const SIDEBAR_WIDTH_KEY = 'fluxget_cloud_sidebar_width';

function loadSavedSidebarWidth(): number {
  try {
    const raw = Number(localStorage.getItem(SIDEBAR_WIDTH_KEY));
    return Number.isFinite(raw) && raw >= 200 && raw <= 460 ? raw : 280;
  } catch {
    return 280;
  }
}

function isArchiveFilename(name: string): boolean {
  return /\.(zip|tar|tgz|tar\.gz|7z)$/i.test(name);
}

function renderTargetIcon(target: CloudExplorerTarget) {
  switch (target.targetKind) {
    case 'gdrive':
      return <Cloud size={15} style={{ color: 'var(--accent-text)', flexShrink: 0 }} />;
    case 'webdav':
      return <HardDrive size={15} style={{ color: 'var(--status-success)', flexShrink: 0 }} />;
    case 'smb':
      return <Server size={15} style={{ color: 'var(--status-bt)', flexShrink: 0 }} />;
    default:
      return <FolderOpen size={15} style={{ color: 'var(--status-warning)', flexShrink: 0 }} />;
  }
}

export const CloudExplorerModal: React.FC<CloudExplorerModalProps> = ({
  open,
  onClose,
  standalone = false,
}) => {
  const showToast = useDownloadStore((s) => s.showToast);
  const openArchivePreview = useDownloadStore((s) => s.openArchivePreview);
  const cloudTransfers = useDownloadStore((s) => s.cloudTransfers);
  const cloudExplorerPreset = useDownloadStore((s) => s.cloudExplorerPreset);
  const setCloudSafetyOpen = useDownloadStore((s) => s.setCloudSafetyOpen);
  const refreshCloudTransfers = useDownloadStore((s) => s.refreshCloudTransfers);
  const startCloudTransfer = useDownloadStore((s) => s.startCloudTransfer);
  const cancelCloudTransfer = useDownloadStore((s) => s.cancelCloudTransfer);
  const clearCloudTransfers = useDownloadStore((s) => s.clearCloudTransfers);

  const [targets, setTargets] = useState<CloudExplorerTarget[]>([]);
  const [loadingTargets, setLoadingTargets] = useState(false);
  const [selectedKey, setSelectedKey] = useState<string>('');
  const [selectedItemIds, setSelectedItemIds] = useState<string[]>([]);
  const [exportFormatsById, setExportFormatsById] = useState<Record<string, string>>({});
  const [downloadingBatch, setDownloadingBatch] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const [activeTab, setActiveTab] = useState<CloudExplorerTab>('browse');
  const [accountsSection, setAccountsSection] = useState<'webdav' | 'gdrive'>('webdav');
  const [maximized, setMaximized] = useState(false);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [sidebarWidth, setSidebarWidth] = useState<number>(loadSavedSidebarWidth);
  const [resizingSidebar, setResizingSidebar] = useState(false);

  // Cloud-to-Cloud streaming transfer state
  const [destKey, setDestKey] = useState<string>('');
  const [destPath, setDestPath] = useState<string>('/');
  const [transferOverwrite, setTransferOverwrite] = useState(true);
  const [startingTransfer, setStartingTransfer] = useState(false);

  const selectedKeyRef = useRef(selectedKey);
  useEffect(() => {
    selectedKeyRef.current = selectedKey;
  }, [selectedKey]);

  const activeTarget = useMemo(
    () => targets.find((t) => t.key === selectedKey) ?? targets[0] ?? null,
    [targets, selectedKey],
  );

  const transferableDestinations = useMemo(
    () =>
      targets.filter(
        (t) =>
          (t.targetKind === 'gdrive' || t.targetKind === 'webdav') &&
          t.connected,
      ),
    [targets],
  );

  const effectiveDestTarget = useMemo(
    () =>
      transferableDestinations.find((t) => t.key === destKey) ??
      transferableDestinations.find((t) => t.key !== activeTarget?.key) ??
      transferableDestinations[0] ??
      null,
    [transferableDestinations, destKey, activeTarget?.key],
  );

  const browser = useRemoteBrowser({
    targetKind: activeTarget?.targetKind ?? 'local',
    profileId: activeTarget?.profileId || null,
    initialPath: activeTarget?.defaultPath ?? '',
    pageSize: 100,
    autoLoad: false,
  });
  const { loadInitial: loadBrowserInitial } = browser;

  const loadTargets = useCallback(
    async (hint?: {
      targetKind?: 'gdrive' | 'webdav' | 'smb' | 'local';
      profileId?: string;
      tab?: CloudExplorerTab;
    }) => {
      setLoadingTargets(true);
      setError(null);
      try {
        const list = await fluxClient.listCloudTargets();
        setTargets(list);
        if (list.length > 0) {
          let picked: CloudExplorerTarget | undefined;
          if (hint?.profileId) {
            picked = list.find((t) => t.profileId === hint.profileId);
          }
          if (!picked && hint?.targetKind === 'gdrive') {
            picked =
              list.find((t) => t.targetKind === 'gdrive' && t.connected) ??
              list.find(
                (t) =>
                  t.targetKind === 'webdav' &&
                  t.profileId.startsWith('rclone-gdrive-') &&
                  t.connected,
              );
            if (!picked) {
              setAccountsSection('gdrive');
              setActiveTab('accounts');
            }
          } else if (!picked && hint?.targetKind === 'webdav') {
            picked = list.find((t) => t.targetKind === 'webdav' && t.connected);
            if (!picked) {
              setAccountsSection('webdav');
              setActiveTab('accounts');
            }
          } else if (!picked && hint?.targetKind) {
            picked = list.find((t) => t.targetKind === hint.targetKind && t.connected);
          }
          if (!picked) {
            picked =
              list.find((t) => t.key === selectedKeyRef.current) ??
              list.find((t) => t.connected) ??
              list[0];
          }
          setSelectedKey(picked.key);
          void loadBrowserInitial(false, {
            targetKind: picked.targetKind,
            profileId: picked.profileId || null,
            folderIdOrPath: picked.defaultPath,
          });
        } else if (hint?.targetKind === 'gdrive' || hint?.targetKind === 'webdav') {
          setAccountsSection(hint.targetKind);
          setActiveTab('accounts');
        }
      } catch (err) {
        setError(err instanceof Error ? err.message : String(err));
      } finally {
        setLoadingTargets(false);
      }
    },
    [loadBrowserInitial],
  );

  useEffect(() => {
    if (!open) return;
    setError(null);
    setNotice(null);
    setSelectedItemIds([]);
    if (cloudExplorerPreset?.tab) {
      setActiveTab(cloudExplorerPreset.tab);
    } else {
      setActiveTab('browse');
    }
    if (
      cloudExplorerPreset?.targetKind === 'gdrive' ||
      cloudExplorerPreset?.targetKind === 'webdav'
    ) {
      setAccountsSection(cloudExplorerPreset.targetKind);
    }
    void loadTargets(cloudExplorerPreset ?? undefined);
    if (isTauriRuntime()) {
      void refreshCloudTransfers().catch(() => {});
    }
  }, [open, cloudExplorerPreset, loadTargets, refreshCloudTransfers]);

  const startResizeSidebar = (e: React.MouseEvent) => {
    e.preventDefault();
    setResizingSidebar(true);
    const startX = e.clientX;
    const startW = sidebarWidth;
    const onMove = (ev: MouseEvent) => {
      const next = Math.min(460, Math.max(200, startW + (ev.clientX - startX)));
      setSidebarWidth(next);
      try {
        localStorage.setItem(SIDEBAR_WIDTH_KEY, String(next));
      } catch {
        // ignore storage errors
      }
    };
    const onUp = () => {
      setResizingSidebar(false);
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  if (!open) return null;

  const handleSelectTarget = (target: CloudExplorerTarget) => {
    setSelectedKey(target.key);
    setSelectedItemIds([]);
    setError(null);
    setNotice(null);
    void browser.loadInitial(false, {
      targetKind: target.targetKind,
      profileId: target.profileId || null,
      folderIdOrPath: target.defaultPath,
      searchQuery: '',
      searchScope: 'currentDir',
    });
  };

  const handleSwitchGdriveAccount = async (accountId: string) => {
    try {
      await fluxClient.gdriveSwitchAccount(accountId);
      showToast('已切換 Google Drive 作用中帳號', 'success');
      await loadTargets({ targetKind: 'gdrive', profileId: accountId });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleRemoveGdriveAccount = async (accountId: string) => {
    try {
      await fluxClient.gdriveRemoveAccount(accountId);
      showToast('已移除 Google Drive 帳號', 'info');
      await loadTargets();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const getItemExportFormat = (item: RemoteBrowseItem): string | undefined => {
    if (!item.isGoogleDoc) return undefined;
    return exportFormatsById[item.id] ?? item.exportFormats?.[0]?.format ?? 'pdf';
  };

  const handleDownloadItem = async (item: RemoteBrowseItem) => {
    if (!activeTarget || item.isFolder) return;
    setError(null);
    try {
      if (activeTarget.targetKind === 'gdrive') {
        const exportFmt = getItemExportFormat(item);
        await fluxClient.gdriveDownloadFile(
          item.id,
          item.isGoogleDoc ? 1 : 16,
          undefined,
          exportFmt,
          activeTarget.profileId || undefined,
        );
        showToast(`已加入 Google Drive 下載：${item.name}`, 'success');
      } else if (activeTarget.targetKind === 'webdav') {
        await fluxClient.webdavDownloadFile(activeTarget.profileId, item.path, item.name);
        showToast(`已加入 WebDAV 下載：${item.name}`, 'success');
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const selectableFiles = browser.items.filter((it) => !it.isFolder);
  const selectedItems = selectableFiles.filter((it) =>
    selectedItemIds.includes(it.id || it.path),
  );
  const allFilesSelected =
    selectableFiles.length > 0 &&
    selectableFiles.every((it) => selectedItemIds.includes(it.id || it.path));

  const handleToggleAllFiles = () => {
    if (allFilesSelected) {
      setSelectedItemIds([]);
    } else {
      setSelectedItemIds(selectableFiles.map((it) => it.id || it.path));
    }
  };

  const canBatchDownload =
    activeTarget?.targetKind === 'gdrive' || activeTarget?.targetKind === 'webdav';

  const handleDownloadSelected = async () => {
    if (!activeTarget || !canBatchDownload || selectedItems.length === 0) return;
    setDownloadingBatch(true);
    setError(null);
    setNotice(null);
    try {
      let count = 0;
      for (const item of selectedItems) {
        if (activeTarget.targetKind === 'gdrive') {
          const exportFmt = getItemExportFormat(item);
          await fluxClient.gdriveDownloadFile(
            item.id,
            item.isGoogleDoc ? 1 : 16,
            undefined,
            exportFmt,
            activeTarget.profileId || undefined,
          );
        } else {
          await fluxClient.webdavDownloadFile(activeTarget.profileId, item.path, item.name);
        }
        count++;
      }
      const msg = `已將 ${count} 個檔案加入多線程高速下載佇列！`;
      setNotice(msg);
      showToast(msg, 'success');
      setSelectedItemIds([]);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setDownloadingBatch(false);
    }
  };

  const canTransferFromActive =
    activeTarget?.targetKind === 'gdrive' || activeTarget?.targetKind === 'webdav';

  const handleTriggerTransfer = async (itemsToSend: RemoteBrowseItem[]) => {
    if (!activeTarget || !effectiveDestTarget || itemsToSend.length === 0) return;
    if (!canTransferFromActive) {
      setError('來源空間目前支援 Google Drive 或 WebDAV 進行零落地雲端對雲端串流傳輸。');
      return;
    }

    setStartingTransfer(true);
    setError(null);
    setNotice(null);
    try {
      const destEndpoint: CloudTransferEndpoint = {
        kind: effectiveDestTarget.targetKind,
        profileId: effectiveDestTarget.profileId || null,
        pathOrId:
          destPath.trim() ||
          (effectiveDestTarget.targetKind === 'gdrive' ? 'root' : '/'),
      };

      for (const item of itemsToSend) {
        const exportFmt = getItemExportFormat(item);
        const filename =
          exportFmt && !item.name.toLowerCase().endsWith(`.${exportFmt}`)
            ? `${item.name}.${exportFmt}`
            : item.name;
        await startCloudTransfer({
          source: {
            kind: activeTarget.targetKind,
            profileId: activeTarget.profileId || null,
            pathOrId: activeTarget.targetKind === 'gdrive' ? item.id : item.path,
            filename,
            exportFormat: exportFmt ?? null,
          },
          destination: destEndpoint,
          overwrite: transferOverwrite,
        });
      }
      const msg = `已啟動 ${itemsToSend.length} 項零落地雲端串流傳輸任務（不佔用本機 SSD）`;
      setNotice(msg);
      showToast(msg, 'success');
      setSelectedItemIds([]);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setStartingTransfer(false);
    }
  };

  const handlePopOutWindow = async () => {
    try {
      await fluxClient.openCloudExplorerWindow();
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const activeError = error || browser.error;
  const activeTransferCount = cloudTransfers.filter(
    (ct) => ct.status === 'transferring' || ct.status === 'queued',
  ).length;

  const cardClassName = [
    'modal-card',
    'cloud-explorer-card',
    !standalone && maximized ? 'cloud-explorer-maximized' : '',
    standalone ? 'cloud-explorer-standalone' : '',
  ]
    .filter(Boolean)
    .join(' ');

  const content = (
    <div className={cardClassName} onClick={(e) => e.stopPropagation()}>
      <div className="modal-header" data-tauri-drag-region={standalone ? true : undefined}>
        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', minWidth: 0, flex: 1 }}>
          <button
            type="button"
            className="btn btn-icon"
            onClick={() => setSidebarCollapsed((v) => !v)}
            title={sidebarCollapsed ? '展開已掛載空間側欄' : '收合已掛載空間側欄'}
            aria-label={sidebarCollapsed ? '展開空間側欄' : '收合空間側欄'}
          >
            {sidebarCollapsed ? <PanelLeftOpen size={15} /> : <PanelLeftClose size={15} />}
          </button>
          <Cloud size={18} style={{ color: 'var(--accent-primary)', flexShrink: 0 }} />
          <h2 style={{ whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}>
            統一雲端與儲存空間總管
          </h2>
          {activeTarget && (
            <span
              className="badge badge-accent"
              style={{ maxWidth: '240px', overflow: 'hidden', textOverflow: 'ellipsis' }}
              title={activeTarget.label}
            >
              {activeTarget.label}
            </span>
          )}
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexShrink: 0 }}>
          <button
            type="button"
            className="btn"
            style={{ height: '28px', fontSize: '12px', padding: '0 10px' }}
            onClick={() => setCloudSafetyOpen(true)}
            title="查看 Google Drive / Rclone 配額上限與建議線程數指南"
          >
            <ShieldCheck size={13} style={{ color: 'var(--accent-text)' }} /> 安全規則
          </button>

          {!standalone && isTauriRuntime() && (
            <button
              type="button"
              className="btn"
              style={{ height: '28px', fontSize: '12px', padding: '0 10px' }}
              onClick={() => void handlePopOutWindow()}
              title="彈出為獨立桌面視窗（可拖到副螢幕、自由調整視窗大小）"
            >
              <ExternalLink size={13} /> 彈出獨立視窗
            </button>
          )}

          {!standalone && (
            <button
              type="button"
              className="btn btn-icon"
              onClick={() => setMaximized((v) => !v)}
              title={maximized ? '還原視窗大小' : '全視窗最大化'}
              aria-label={maximized ? '還原視窗大小' : '全視窗最大化'}
            >
              {maximized ? <Minimize2 size={15} /> : <Maximize2 size={15} />}
            </button>
          )}

          {standalone ? (
            <button
              type="button"
              className="btn"
              style={{ height: '28px', fontSize: '12px', padding: '0 10px' }}
              onClick={() => void fluxClient.focusMainWindow()}
              title="切換回 FluxGet 下載主視窗"
            >
              返回主視窗
            </button>
          ) : (
            <button type="button" className="btn btn-icon btn-ghost" onClick={onClose} title="關閉">
              <X size={16} />
            </button>
          )}
        </div>
      </div>

      <div className="cloud-split-layout">
        {/* Left Resizable & Collapsible Mounted Spaces Sidebar */}
        {!sidebarCollapsed && (
          <>
            <aside
              className="cloud-sidebar-pane"
              style={{ width: `${sidebarWidth}px` }}
            >
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: '6px',
                  flexShrink: 0,
                }}
              >
                <span style={{ fontSize: '11.5px', fontWeight: 700, color: 'var(--text-secondary)' }}>
                  所有已掛載空間 ({targets.length})
                </span>
                <button
                  type="button"
                  className="btn btn-icon"
                  style={{ width: '24px', height: '24px' }}
                  disabled={loadingTargets}
                  onClick={() => void loadTargets()}
                  title="重新整理空間清單"
                >
                  <RefreshCw size={12} />
                </button>
              </div>

              <div className="cloud-sidebar-list">
                {loadingTargets && targets.length === 0 ? (
                  <div style={{ fontSize: '12px', color: 'var(--text-muted)', padding: '12px 4px', display: 'flex', alignItems: 'center', gap: '6px' }}>
                    <Loader2 size={13} /> 載入雲端空間中...
                  </div>
                ) : (
                  targets.map((t) => {
                    const isSelected = activeTarget?.key === t.key;
                    return (
                      <div
                        key={t.key}
                        className={`cloud-target-card ${isSelected ? 'selected' : ''}`}
                        onClick={() => handleSelectTarget(t)}
                        title={`${t.label}\n${t.sublabel || t.targetKind}`}
                      >
                        <div className="cloud-target-top">
                          <div className="cloud-target-title">
                            {renderTargetIcon(t)}
                            <span className="cloud-target-title-text">{t.label}</span>
                          </div>
                          {t.isActive && (
                            <span className="badge badge-success" style={{ fontSize: '10px', padding: '1px 6px', flexShrink: 0 }}>
                              預設
                            </span>
                          )}
                        </div>
                        <div className="cloud-target-sublabel">
                          {t.sublabel || t.targetKind}
                        </div>

                        {t.targetKind === 'gdrive' && t.profileId && (
                          <div
                            style={{ display: 'flex', gap: '4px', marginTop: '4px', flexWrap: 'wrap' }}
                            onClick={(e) => e.stopPropagation()}
                          >
                            {!t.isActive && (
                              <button
                                type="button"
                                className="btn"
                                style={{ height: '22px', fontSize: '10.5px', padding: '0 7px' }}
                                onClick={() => void handleSwitchGdriveAccount(t.profileId)}
                              >
                                設為預設
                              </button>
                            )}
                            <button
                              type="button"
                              className="btn btn-danger-soft"
                              style={{ height: '22px', fontSize: '10.5px', padding: '0 7px' }}
                              onClick={() => void handleRemoveGdriveAccount(t.profileId)}
                              title="移除此 Google Drive 帳號"
                            >
                              <Trash2 size={10} />
                            </button>
                          </div>
                        )}
                      </div>
                    );
                  })
                )}
              </div>

              <div style={{ borderTop: '1px solid var(--border-subtle)', paddingTop: '8px', flexShrink: 0 }}>
                <button
                  type="button"
                  className="btn"
                  style={{ width: '100%', height: '30px', fontSize: '12px', justifyContent: 'center' }}
                  onClick={() => setActiveTab('accounts')}
                >
                  <Settings2 size={13} /> 管理空間與帳號
                </button>
              </div>
            </aside>

            <div
              className={`cloud-split-resizer ${resizingSidebar ? 'resizing' : ''}`}
              title="左右拖拉調整左側空間欄寬度"
              onMouseDown={startResizeSidebar}
            />
          </>
        )}

        {/* Right Workspace Column with 4-Tab Segmented Switcher */}
        <div className="cloud-workspace-pane">
          <div className="cloud-tabs-bar">
            <div className="segmented-switch" role="tablist" aria-label="雲端總管工作分頁">
              <button
                type="button"
                role="tab"
                aria-selected={activeTab === 'browse'}
                className={`segmented-btn ${activeTab === 'browse' ? 'active' : ''}`}
                onClick={() => setActiveTab('browse')}
              >
                <Folder size={13} /> 檔案瀏覽
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={activeTab === 'upload'}
                className={`segmented-btn ${activeTab === 'upload' ? 'active' : ''}`}
                onClick={() => setActiveTab('upload')}
              >
                <UploadCloud size={13} /> 上傳至此目錄
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={activeTab === 'transfer'}
                className={`segmented-btn ${activeTab === 'transfer' ? 'active' : ''}`}
                onClick={() => setActiveTab('transfer')}
              >
                <ArrowRightLeft size={13} /> 雲端對雲端串流
                {(activeTransferCount > 0 || cloudTransfers.length > 0) && (
                  <span
                    className={`badge ${activeTransferCount > 0 ? 'badge-accent' : ''}`}
                    style={{ fontSize: '10px', padding: '0 5px', marginLeft: '2px' }}
                  >
                    {activeTransferCount > 0 ? activeTransferCount : cloudTransfers.length}
                  </span>
                )}
              </button>
              <button
                type="button"
                role="tab"
                aria-selected={activeTab === 'accounts'}
                className={`segmented-btn ${activeTab === 'accounts' ? 'active' : ''}`}
                onClick={() => setActiveTab('accounts')}
              >
                <Settings2 size={13} /> 空間與帳號管理
              </button>
            </div>
          </div>

          {activeError && <div className="alert-banner danger">{activeError}</div>}
          {notice && <div className="alert-banner info">{notice}</div>}

          {activeTab === 'browse' && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: '10px', flex: 1, minHeight: 0 }}>
              {/* Path & Selected Transfer Bar */}
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: '6px', minWidth: 0, flex: 1 }}>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '28px', fontSize: '11.5px', padding: '0 9px', flexShrink: 0 }}
                    disabled={browser.loading || !browser.canGoUp || browser.parentPath === null}
                    onClick={() => {
                      if (browser.parentPath !== null) {
                        setSelectedItemIds([]);
                        void browser.navigateTo(browser.parentPath);
                      }
                    }}
                  >
                    <ArrowUp size={12} /> 上一層
                  </button>
                  <span
                    className="mono"
                    style={{
                      fontSize: '12px',
                      color: 'var(--accent-text)',
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                    }}
                    title={browser.currentPath || '/'}
                  >
                    {activeTarget?.label ? `[${activeTarget.label}] ` : ''}
                    {browser.currentLabel || browser.currentPath || '/'}
                  </span>
                </div>

                {selectedItems.length > 0 && canTransferFromActive && transferableDestinations.length > 0 && (
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '28px', fontSize: '11.5px', flexShrink: 0 }}
                    onClick={() => setActiveTab('transfer')}
                  >
                    <ArrowRightLeft size={12} /> 雲端串流 ({selectedItems.length})
                  </button>
                )}
              </div>

              <RemoteSortSearchBar
                allowScopes={activeTarget?.targetKind !== 'smb'}
                showSizeDateFilters
                query={browser.query}
                onChange={browser.setQueryPatch}
                onRefresh={() => void browser.loadInitial(true)}
                onReset={() => browser.resetFilters(true)}
                loading={browser.loading}
                fromCache={browser.fromCache}
                cachedAtMs={browser.cachedAtMs}
                truncated={browser.truncated}
                totalMatched={browser.totalMatched}
                itemCount={browser.items.length}
              />

              {/* Items List */}
              <div
                style={{
                  flex: 1,
                  minHeight: '160px',
                  border: '1px solid var(--border-subtle)',
                  borderRadius: '12px',
                  overflowY: 'auto',
                  background: 'var(--bg-sidebar)',
                }}
              >
                {browser.loading ? (
                  <div style={{ padding: '36px', textAlign: 'center', color: 'var(--text-muted)' }}>
                    <Loader2 size={18} /> 正在讀取空間目錄內容...
                  </div>
                ) : browser.items.length === 0 ? (
                  <div style={{ padding: '36px', textAlign: 'center', color: 'var(--text-muted)' }}>
                    此目錄內沒有符合條件的項目。
                  </div>
                ) : (
                  browser.items.map((item) => {
                    const key = item.id || item.path;
                    const checked = selectedItemIds.includes(key);
                    const exportOptions = item.exportFormats ?? [];
                    const selectedExport = getItemExportFormat(item);
                    const isArch = !item.isFolder && isArchiveFilename(item.name);
                    const canLocalPeek =
                      isArch && (activeTarget?.targetKind === 'local' || activeTarget?.targetKind === 'smb');

                    return (
                      <div
                        key={key}
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'space-between',
                          gap: '8px',
                          padding: '8px 12px',
                          borderBottom: '1px solid var(--border-subtle)',
                          cursor: item.isFolder ? 'pointer' : 'default',
                        }}
                        onDoubleClick={() => {
                          if (item.isFolder) {
                            setSelectedItemIds([]);
                            void browser.navigateTo(activeTarget?.targetKind === 'gdrive' ? item.id : item.path);
                          }
                        }}
                      >
                        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', minWidth: 0, flex: 1 }}>
                          {item.isFolder ? (
                            <Folder size={15} style={{ color: 'var(--status-warning)', flexShrink: 0 }} />
                          ) : (
                            <input
                              type="checkbox"
                              className="task-checkbox"
                              checked={checked}
                              onChange={() =>
                                setSelectedItemIds((prev) =>
                                  prev.includes(key) ? prev.filter((x) => x !== key) : [...prev, key],
                                )
                              }
                            />
                          )}
                          {!item.isFolder &&
                            (item.isGoogleDoc ? (
                              <FileText size={14} style={{ color: 'var(--status-warning)', flexShrink: 0 }} />
                            ) : (
                              <FileIcon size={14} style={{ color: 'var(--accent-text)', flexShrink: 0 }} />
                            ))}
                          <span
                            style={{
                              overflow: 'hidden',
                              textOverflow: 'ellipsis',
                              whiteSpace: 'nowrap',
                              fontSize: '12.5px',
                              fontWeight: item.isFolder ? 600 : 400,
                            }}
                            title={item.path || item.name}
                          >
                            {item.name}
                          </span>
                          {(item.sha256Checksum || item.md5Checksum) && (
                            <span className="badge badge-success" style={{ fontSize: '10px', padding: '1px 5px' }}>
                              <ShieldCheck size={9} /> {item.sha256Checksum ? 'SHA-256' : 'MD5'}
                            </span>
                          )}
                        </div>

                        <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexShrink: 0 }}>
                          {item.isGoogleDoc && exportOptions.length > 0 && (
                            <select
                              aria-label={`匯出 ${item.name} 格式`}
                              className="select-control"
                              style={{ width: 'auto', minHeight: '24px', height: '24px', padding: '0 6px', fontSize: '11px' }}
                              value={selectedExport}
                              onChange={(e) =>
                                setExportFormatsById((prev) => ({ ...prev, [item.id]: e.target.value }))
                              }
                            >
                              {exportOptions.map((opt) => (
                                <option key={opt.format} value={opt.format}>
                                  {opt.label}
                                </option>
                              ))}
                            </select>
                          )}
                          {!item.isFolder && !item.isGoogleDoc && (
                            <span className="num-tabular" style={{ fontSize: '11.5px', color: 'var(--text-secondary)' }}>
                              {formatBytes(item.size)}
                            </span>
                          )}
                          {item.isFolder ? (
                            <button
                              type="button"
                              className="btn"
                              style={{ height: '24px', fontSize: '11px', padding: '0 9px' }}
                              onClick={() => {
                                setSelectedItemIds([]);
                                void browser.navigateTo(activeTarget?.targetKind === 'gdrive' ? item.id : item.path);
                              }}
                            >
                              進入
                            </button>
                          ) : (
                            <>
                              {canLocalPeek && (
                                <button
                                  type="button"
                                  className="btn"
                                  style={{ height: '24px', fontSize: '11px', padding: '0 7px' }}
                                  title="檢視壓縮檔內容與安全檢查"
                                  onClick={() =>
                                    openArchivePreview({
                                      mode: 'local',
                                      filePath: item.path,
                                      filename: item.name,
                                    })
                                  }
                                >
                                  <Archive size={11} /> 預覽
                                </button>
                              )}
                              {canTransferFromActive && transferableDestinations.length > 0 && (
                                <button
                                  type="button"
                                  className="btn"
                                  style={{ height: '24px', fontSize: '11px', padding: '0 7px' }}
                                  title="零落地串流傳送至另一雲端"
                                  onClick={() => {
                                    setSelectedItemIds([key]);
                                    setActiveTab('transfer');
                                  }}
                                >
                                  <ArrowRightLeft size={11} /> 雲傳
                                </button>
                              )}
                              {canBatchDownload && (
                                <button
                                  type="button"
                                  className="btn btn-primary"
                                  style={{ height: '24px', fontSize: '11px', padding: '0 9px' }}
                                  onClick={() => void handleDownloadItem(item)}
                                >
                                  <Download size={11} /> 下載
                                </button>
                              )}
                            </>
                          )}
                        </div>
                      </div>
                    );
                  })
                )}
              </div>

              {browser.hasMore && (
                <div style={{ display: 'flex', justifyContent: 'center', gap: '8px' }}>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '26px', fontSize: '11.5px' }}
                    disabled={browser.loadingMore}
                    onClick={() => void browser.loadMore()}
                  >
                    載入更多
                  </button>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '26px', fontSize: '11.5px' }}
                    disabled={browser.loadingAll}
                    onClick={() => void browser.loadAll()}
                  >
                    載入全部
                  </button>
                </div>
              )}

              {/* Browse Tab Footer Actions */}
              {canBatchDownload && (
                <div
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: '8px',
                    paddingTop: '6px',
                    borderTop: '1px solid var(--border-subtle)',
                    flexWrap: 'wrap',
                  }}
                >
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '30px', fontSize: '12px' }}
                    onClick={handleToggleAllFiles}
                    disabled={selectableFiles.length === 0}
                  >
                    <CheckSquare size={13} />{' '}
                    {allFilesSelected ? '取消全選' : `全選檔案 (${selectableFiles.length})`}
                  </button>

                  <button
                    type="button"
                    className="btn btn-primary"
                    style={{ height: '30px', fontSize: '12px' }}
                    disabled={selectedItems.length === 0 || downloadingBatch}
                    onClick={() => void handleDownloadSelected()}
                  >
                    {downloadingBatch ? <Loader2 size={13} /> : <Download size={13} />}
                    多線程高速下載所選 ({selectedItems.length})
                  </button>
                </div>
              )}
            </div>
          )}

          {activeTab === 'upload' && (
            <CloudUploadTab
              activeTarget={activeTarget}
              currentPath={browser.currentPath || '/'}
              currentLabel={browser.currentLabel || browser.currentPath || '/'}
              isActiveTab={open && activeTab === 'upload'}
              onUploaded={async () => {
                await browser.loadInitial(true);
              }}
              onGoAccounts={() => setActiveTab('accounts')}
              onNotice={(msg) => {
                setError(null);
                setNotice(msg || null);
              }}
              onError={(msg) => setError(msg || null)}
            />
          )}

          {activeTab === 'transfer' && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: '12px', flex: 1, minHeight: 0, overflowY: 'auto' }}>
              <div className="panel-box" style={{ display: 'grid', gap: '10px' }}>
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: '6px', fontSize: '13px', fontWeight: 700 }}>
                    <ArrowRightLeft size={15} style={{ color: 'var(--accent-primary)' }} />
                    <span>雲端對雲端零落地串流傳輸（RAM 串流管線，不佔用本機 SSD）</span>
                  </div>
                  {cloudTransfers.some(
                    (t) => t.status === 'completed' || t.status === 'failed' || t.status === 'cancelled',
                  ) && (
                    <button
                      type="button"
                      className="btn"
                      style={{ height: '26px', fontSize: '11.5px', padding: '0 9px' }}
                      onClick={() => void clearCloudTransfers()}
                    >
                      清除已結束紀錄
                    </button>
                  )}
                </div>

                {transferableDestinations.length > 0 ? (
                  <div style={{ display: 'grid', gap: '10px', padding: '10px', borderRadius: '10px', background: 'var(--bg-sidebar)' }}>
                    <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr auto', gap: '8px', alignItems: 'end' }}>
                      <div className="form-field" style={{ marginBottom: 0 }}>
                        <label style={{ fontSize: '11.5px' }}>目標雲端空間</label>
                        <select
                          className="select-control"
                          style={{ minHeight: '32px', height: '32px', fontSize: '12px' }}
                          value={effectiveDestTarget?.key ?? ''}
                          onChange={(e) => {
                            const nextKey = e.target.value;
                            setDestKey(nextKey);
                            const t = transferableDestinations.find((x) => x.key === nextKey);
                            setDestPath(t?.defaultPath ?? '/');
                          }}
                        >
                          {transferableDestinations.map((t) => (
                            <option key={t.key} value={t.key}>
                              {t.label} ({t.sublabel})
                            </option>
                          ))}
                        </select>
                      </div>

                      <div className="form-field" style={{ marginBottom: 0 }}>
                        <label style={{ fontSize: '11.5px' }}>目標遠端路徑 / 資料夾 ID</label>
                        <input
                          type="text"
                          className="input-control mono"
                          style={{ minHeight: '32px', height: '32px', fontSize: '12px' }}
                          value={destPath}
                          onChange={(e) => setDestPath(e.target.value)}
                          placeholder={effectiveDestTarget?.targetKind === 'gdrive' ? 'root 或資料夾 ID' : '/FluxGetTransfer'}
                        />
                      </div>

                      <button
                        type="button"
                        className="btn btn-primary"
                        style={{ height: '32px', fontSize: '12px' }}
                        disabled={
                          startingTransfer ||
                          selectedItems.length === 0 ||
                          !canTransferFromActive ||
                          !effectiveDestTarget
                        }
                        onClick={() => void handleTriggerTransfer(selectedItems)}
                      >
                        {startingTransfer ? <Loader2 size={13} /> : <ArrowRightLeft size={13} />}
                        開始串流傳送 ({selectedItems.length})
                      </button>
                    </div>

                    <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
                      <label style={{ display: 'flex', alignItems: 'center', gap: '6px', fontSize: '12px', cursor: 'pointer' }}>
                        <input
                          type="checkbox"
                          className="task-checkbox"
                          checked={transferOverwrite}
                          onChange={(e) => setTransferOverwrite(e.target.checked)}
                        />
                        目標存在同名檔案時覆寫
                      </label>
                      {selectedItems.length === 0 && (
                        <button
                          type="button"
                          className="btn"
                          style={{ height: '25px', fontSize: '11.5px', padding: '0 9px' }}
                          onClick={() => setActiveTab('browse')}
                        >
                          先至「檔案瀏覽」勾選來源檔案 →
                        </button>
                      )}
                    </div>

                    {effectiveDestTarget && (
                      <CloudFolderPicker
                        targetKey={
                          effectiveDestTarget.targetKind === 'gdrive'
                            ? 'gdrive'
                            : effectiveDestTarget.key
                        }
                        value={destPath}
                        onSelect={setDestPath}
                      />
                    )}
                  </div>
                ) : (
                  <div style={{ fontSize: '12.5px', color: 'var(--text-muted)' }}>
                    尚未連結可作為目標的雲端空間（需先設定 Google Drive 或 WebDAV 空間）。
                  </div>
                )}

                {cloudTransfers.length > 0 && (
                  <div style={{ display: 'grid', gap: '6px' }}>
                    {cloudTransfers.map((tr) => {
                      const active = tr.status === 'queued' || tr.status === 'transferring';
                      return (
                        <div
                          key={tr.id}
                          style={{
                            display: 'grid',
                            gap: '4px',
                            padding: '8px 10px',
                            borderRadius: '8px',
                            background: 'var(--bg-sidebar)',
                            border: '1px solid var(--border-subtle)',
                            fontSize: '12px',
                          }}
                        >
                          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
                            <div style={{ minWidth: 0, flex: 1 }}>
                              <strong style={{ marginRight: '6px' }}>{tr.filename}</strong>
                              <span style={{ color: 'var(--text-muted)' }}>
                                {tr.sourceLabel} → {tr.destLabel} ({tr.destPath})
                              </span>
                            </div>
                            <div className="num-tabular" style={{ display: 'flex', alignItems: 'center', gap: '8px', flexShrink: 0 }}>
                              <span>
                                {tr.totalBytes
                                  ? `${formatBytes(tr.transferredBytes)} / ${formatBytes(tr.totalBytes)} (${tr.percent.toFixed(1)}%)`
                                  : formatBytes(tr.transferredBytes)}
                                {active && tr.speedBps > 0 ? ` · ${formatSpeed(tr.speedBps)}` : ''}
                              </span>
                              <span
                                className={`badge ${
                                  tr.status === 'completed'
                                    ? 'badge-success'
                                    : tr.status === 'failed' || tr.status === 'cancelled'
                                      ? 'badge-danger'
                                      : 'badge-accent'
                                }`}
                              >
                                {tr.status}
                              </span>
                              {active && (
                                <button
                                  type="button"
                                  className="btn btn-danger-soft"
                                  style={{ height: '22px', fontSize: '10.5px', padding: '0 7px' }}
                                  onClick={() => void cancelCloudTransfer(tr.id)}
                                >
                                  取消
                                </button>
                              )}
                            </div>
                          </div>
                          {active && (
                            <div className="progress-track" style={{ height: '5px' }}>
                              <div
                                className="progress-fill"
                                style={{ width: `${Math.max(4, Math.min(100, tr.percent))}%` }}
                              />
                            </div>
                          )}
                          {tr.errorMessage && (
                            <div style={{ color: 'var(--status-danger)', fontSize: '11.5px' }}>
                              {tr.errorMessage}
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            </div>
          )}

          {activeTab === 'accounts' && (
            <CloudAccountsTab
              initialSection={accountsSection}
              onTargetsChanged={async (hint) => {
                await loadTargets(hint);
              }}
              onJumpBrowse={(targetKind, profileId) => {
                setActiveTab('browse');
                void loadTargets({ targetKind, profileId, tab: 'browse' });
              }}
              onOpenSafety={() => setCloudSafetyOpen(true)}
              onNotice={(msg) => {
                setError(null);
                setNotice(msg || null);
              }}
              onError={(msg) => setError(msg || null)}
            />
          )}
        </div>
      </div>
    </div>
  );

  if (standalone) {
    return <div className="cloud-standalone-shell">{content}</div>;
  }

  return (
    <div className="modal-backdrop" onClick={onClose}>
      {content}
    </div>
  );
};
