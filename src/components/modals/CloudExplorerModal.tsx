import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Archive,
  ArrowRightLeft,
  ArrowUp,
  Cloud,
  Download,
  File as FileIcon,
  FileText,
  Folder,
  FolderOpen,
  HardDrive,
  Loader2,
  Plus,
  RefreshCw,
  Server,
  ShieldCheck,
  Trash2,
  X,
} from 'lucide-react';
import { useRemoteBrowser } from '../../hooks/useRemoteBrowser';
import { fluxClient, isTauriRuntime } from '../../ipc/client';
import type {
  CloudExplorerTarget,
  CloudTransferEndpoint,
  RemoteBrowseItem,
} from '../../ipc/types';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { formatBytes, formatSpeed } from '../../utils/format';
import { CloudFolderPicker } from '../common/CloudFolderPicker';
import { RemoteSortSearchBar } from '../common/RemoteSortSearchBar';

interface CloudExplorerModalProps {
  open: boolean;
  onClose: () => void;
}

function isArchiveFilename(name: string): boolean {
  return /\.(zip|tar|tgz|tar\.gz|7z)$/i.test(name);
}

function renderTargetIcon(target: CloudExplorerTarget) {
  switch (target.targetKind) {
    case 'gdrive':
      return <Cloud size={14} style={{ color: 'var(--accent-text)', flexShrink: 0 }} />;
    case 'webdav':
      return <HardDrive size={14} style={{ color: '#30d158', flexShrink: 0 }} />;
    case 'smb':
      return <Server size={14} style={{ color: '#bf5af2', flexShrink: 0 }} />;
    default:
      return <FolderOpen size={14} style={{ color: 'var(--status-warning)', flexShrink: 0 }} />;
  }
}

export const CloudExplorerModal: React.FC<CloudExplorerModalProps> = ({ open, onClose }) => {
  const showToast = useDownloadStore((s) => s.showToast);
  const setGoogleDriveOpen = useDownloadStore((s) => s.setGoogleDriveOpen);
  const setWebdavOpen = useDownloadStore((s) => s.setWebdavOpen);
  const openArchivePreview = useDownloadStore((s) => s.openArchivePreview);
  const cloudTransfers = useDownloadStore((s) => s.cloudTransfers);
  const refreshCloudTransfers = useDownloadStore((s) => s.refreshCloudTransfers);
  const startCloudTransfer = useDownloadStore((s) => s.startCloudTransfer);
  const cancelCloudTransfer = useDownloadStore((s) => s.cancelCloudTransfer);
  const clearCloudTransfers = useDownloadStore((s) => s.clearCloudTransfers);

  const [targets, setTargets] = useState<CloudExplorerTarget[]>([]);
  const [loadingTargets, setLoadingTargets] = useState(false);
  const [selectedKey, setSelectedKey] = useState<string>('');
  const [selectedItemIds, setSelectedItemIds] = useState<string[]>([]);
  const [exportFormatsById, setExportFormatsById] = useState<Record<string, string>>({});
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  // Cloud-to-Cloud streaming transfer drawer state (#03)
  const [transferDrawerOpen, setTransferDrawerOpen] = useState(false);
  const [destKey, setDestKey] = useState<string>('');
  const [destPath, setDestPath] = useState<string>('/');
  const [transferOverwrite, setTransferOverwrite] = useState(true);
  const [startingTransfer, setStartingTransfer] = useState(false);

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

  const loadTargets = useCallback(async () => {
    setLoadingTargets(true);
    setError(null);
    try {
      const list = await fluxClient.listCloudTargets();
      setTargets(list);
      if (list.length > 0) {
        const picked =
          list.find((t) => t.key === selectedKey) ??
          list.find((t) => t.connected) ??
          list[0];
        setSelectedKey(picked.key);
        void loadBrowserInitial(false, {
          targetKind: picked.targetKind,
          profileId: picked.profileId || null,
          folderIdOrPath: picked.defaultPath,
        });
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoadingTargets(false);
    }
  }, [selectedKey, loadBrowserInitial]);

  useEffect(() => {
    if (!open) return;
    setError(null);
    setNotice(null);
    setSelectedItemIds([]);
    void loadTargets();
    if (isTauriRuntime()) {
      void refreshCloudTransfers().catch(() => {});
    }
  }, [open, loadTargets, refreshCloudTransfers]);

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
      await loadTargets();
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

  const canTransferFromActive =
    activeTarget?.targetKind === 'gdrive' || activeTarget?.targetKind === 'webdav';

  const selectedItems = browser.items.filter(
    (it) => !it.isFolder && selectedItemIds.includes(it.id || it.path),
  );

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

  const activeError = error || browser.error;

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(1060px, 97vw)', height: 'min(760px, 92vh)' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
            <Cloud size={18} style={{ color: 'var(--accent-primary)' }} />
            <h2>統一雲端與儲存空間總管 (Multi-Account GDrive / WebDAV / SMB / Local)</h2>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
            <button
              type="button"
              className={`btn ${transferDrawerOpen || cloudTransfers.length > 0 ? 'btn-primary' : ''}`}
              style={{ height: '28px', fontSize: '12px' }}
              onClick={() => setTransferDrawerOpen((v) => !v)}
            >
              <ArrowRightLeft size={13} /> 雲端對雲端串流 ({cloudTransfers.length})
            </button>
            <button type="button" className="btn btn-icon btn-ghost" onClick={onClose}>
              <X size={16} />
            </button>
          </div>
        </div>

        <div
          className="modal-body"
          style={{
            display: 'grid',
            gridTemplateColumns: '245px 1fr',
            gap: '12px',
            overflow: 'hidden',
            padding: '14px 16px',
          }}
        >
          {/* Left Unified Targets Sidebar */}
          <div
            className="panel-box"
            style={{
              padding: '10px',
              display: 'flex',
              flexDirection: 'column',
              gap: '8px',
              minHeight: 0,
              overflowY: 'auto',
              background: 'var(--bg-sidebar)',
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '4px' }}>
              <span style={{ fontSize: '11.5px', fontWeight: 700, color: 'var(--text-secondary)' }}>
                所有已掛載空間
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

            {loadingTargets && targets.length === 0 ? (
              <div style={{ fontSize: '12px', color: 'var(--text-muted)', padding: '12px 4px' }}>
                <Loader2 size={13} /> 載入雲端空間中...
              </div>
            ) : (
              <div style={{ display: 'grid', gap: '4px' }}>
                {targets.map((t) => {
                  const isSelected = activeTarget?.key === t.key;
                  return (
                    <div
                      key={t.key}
                      style={{
                        borderRadius: '8px',
                        border: isSelected
                          ? '1px solid var(--accent-primary)'
                          : '1px solid var(--border-subtle)',
                        background: isSelected ? 'var(--accent-soft)' : 'var(--bg-surface)',
                        padding: '7px 9px',
                        cursor: 'pointer',
                        display: 'grid',
                        gap: '3px',
                      }}
                      onClick={() => handleSelectTarget(t)}
                    >
                      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '6px' }}>
                        <span style={{ display: 'flex', alignItems: 'center', gap: '6px', minWidth: 0, fontWeight: 600, fontSize: '12.5px' }}>
                          {renderTargetIcon(t)}
                          <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                            {t.label}
                          </span>
                        </span>
                        {t.isActive && (
                          <span className="badge badge-success" style={{ fontSize: '10px', padding: '1px 5px' }}>
                            預設
                          </span>
                        )}
                      </div>
                      <div
                        style={{
                          fontSize: '11px',
                          color: 'var(--text-muted)',
                          overflow: 'hidden',
                          textOverflow: 'ellipsis',
                          whiteSpace: 'nowrap',
                        }}
                        title={t.sublabel}
                      >
                        {t.sublabel || t.targetKind}
                      </div>

                      {t.targetKind === 'gdrive' && t.profileId && (
                        <div style={{ display: 'flex', gap: '4px', marginTop: '3px' }} onClick={(e) => e.stopPropagation()}>
                          {!t.isActive && (
                            <button
                              type="button"
                              className="btn"
                              style={{ height: '22px', fontSize: '10.5px', padding: '0 6px' }}
                              onClick={() => void handleSwitchGdriveAccount(t.profileId)}
                            >
                              設為預設
                            </button>
                          )}
                          <button
                            type="button"
                            className="btn btn-danger-soft"
                            style={{ height: '22px', fontSize: '10.5px', padding: '0 6px' }}
                            onClick={() => void handleRemoveGdriveAccount(t.profileId)}
                            title="移除此 Google Drive 帳號"
                          >
                            <Trash2 size={10} />
                          </button>
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            )}

            <div style={{ borderTop: '1px solid var(--border-subtle)', paddingTop: '8px', display: 'grid', gap: '5px' }}>
              <button
                type="button"
                className="btn"
                style={{ height: '28px', fontSize: '11.5px', justifyContent: 'flex-start' }}
                onClick={() => {
                  onClose();
                  setGoogleDriveOpen(true);
                }}
              >
                <Plus size={12} /> 新增 / 管理 Google 帳號
              </button>
              <button
                type="button"
                className="btn"
                style={{ height: '28px', fontSize: '11.5px', justifyContent: 'flex-start' }}
                onClick={() => {
                  onClose();
                  setWebdavOpen(true);
                }}
              >
                <Plus size={12} /> 新增 / 管理 WebDAV 伺服器
              </button>
            </div>
          </div>

          {/* Right Browser + Cloud-to-Cloud Transfer Column */}
          <div style={{ display: 'flex', flexDirection: 'column', gap: '10px', minWidth: 0, minHeight: 0 }}>
            {activeError && <div className="alert-banner danger">{activeError}</div>}
            {notice && <div className="alert-banner info">{notice}</div>}

            {/* Current Path + Quick Actions */}
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: '6px', minWidth: 0, flex: 1 }}>
                <button
                  type="button"
                  className="btn"
                  style={{ height: '28px', fontSize: '11.5px', padding: '0 8px' }}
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
                  className="btn btn-primary"
                  style={{ height: '28px', fontSize: '11.5px' }}
                  onClick={() => {
                    setTransferDrawerOpen(true);
                  }}
                >
                  <ArrowRightLeft size={12} /> 傳送已選 ({selectedItems.length}) 至其他雲端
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
                borderRadius: '10px',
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
                        padding: '7px 12px',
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
                        {!item.isFolder && (
                          item.isGoogleDoc ? (
                            <FileText size={14} style={{ color: 'var(--status-warning)', flexShrink: 0 }} />
                          ) : (
                            <FileIcon size={14} style={{ color: 'var(--accent-text)', flexShrink: 0 }} />
                          )
                        )}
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
                            style={{ height: '24px', fontSize: '11px', padding: '0 8px' }}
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
                                  setTransferDrawerOpen(true);
                                }}
                              >
                                <ArrowRightLeft size={11} /> 雲傳
                              </button>
                            )}
                            {(activeTarget?.targetKind === 'gdrive' || activeTarget?.targetKind === 'webdav') && (
                              <button
                                type="button"
                                className="btn btn-primary"
                                style={{ height: '24px', fontSize: '11px', padding: '0 8px' }}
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

            {/* Cloud-to-Cloud Streaming Transfer Drawer (#03) */}
            {(transferDrawerOpen || cloudTransfers.length > 0) && (
              <div
                className="panel-box"
                style={{
                  padding: '10px 12px',
                  display: 'grid',
                  gap: '8px',
                  maxHeight: '245px',
                  overflowY: 'auto',
                  background: 'var(--bg-surface)',
                }}
              >
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: '6px', fontSize: '12px', fontWeight: 700 }}>
                    <ArrowRightLeft size={14} style={{ color: 'var(--accent-primary)' }} />
                    <span>雲端對雲端零落地串流傳輸（RAM 串流管線，不佔用本機 SSD）</span>
                  </div>
                  {cloudTransfers.some(
                    (t) => t.status === 'completed' || t.status === 'failed' || t.status === 'cancelled',
                  ) && (
                    <button
                      type="button"
                      className="btn"
                      style={{ height: '24px', fontSize: '11px', padding: '0 8px' }}
                      onClick={() => void clearCloudTransfers()}
                    >
                      清除已結束紀錄
                    </button>
                  )}
                </div>

                {transferDrawerOpen && transferableDestinations.length > 0 && (
                  <div style={{ display: 'grid', gap: '8px', padding: '8px', borderRadius: '8px', background: 'var(--bg-sidebar)' }}>
                    <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr auto', gap: '8px', alignItems: 'end' }}>
                      <div className="form-field" style={{ marginBottom: 0 }}>
                        <label style={{ fontSize: '11px' }}>目標雲端空間</label>
                        <select
                          className="select-control"
                          style={{ minHeight: '30px', height: '30px', fontSize: '12px' }}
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
                        <label style={{ fontSize: '11px' }}>目標遠端路徑 / 資料夾 ID</label>
                        <input
                          type="text"
                          className="input-control mono"
                          style={{ minHeight: '30px', height: '30px', fontSize: '12px' }}
                          value={destPath}
                          onChange={(e) => setDestPath(e.target.value)}
                          placeholder={effectiveDestTarget?.targetKind === 'gdrive' ? 'root 或資料夾 ID' : '/FluxGetTransfer'}
                        />
                      </div>

                      <button
                        type="button"
                        className="btn btn-primary"
                        style={{ height: '30px', fontSize: '12px' }}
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
                      <label style={{ display: 'flex', alignItems: 'center', gap: '6px', fontSize: '11.5px', cursor: 'pointer' }}>
                        <input
                          type="checkbox"
                          checked={transferOverwrite}
                          onChange={(e) => setTransferOverwrite(e.target.checked)}
                        />
                        目標存在同名檔案時覆寫
                      </label>
                      {selectedItems.length === 0 && (
                        <span style={{ fontSize: '11.5px', color: 'var(--text-muted)' }}>
                          請於上方列表勾選要傳送至目標雲端的檔案
                        </span>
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
                            padding: '6px 9px',
                            borderRadius: '7px',
                            background: 'var(--bg-sidebar)',
                            border: '1px solid var(--border-subtle)',
                            fontSize: '11.5px',
                          }}
                        >
                          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px' }}>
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
                            <div style={{ color: 'var(--status-danger)', fontSize: '11px' }}>
                              {tr.errorMessage}
                            </div>
                          )}
                        </div>
                      );
                    })}
                  </div>
                )}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
