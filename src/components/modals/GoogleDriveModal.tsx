import React, { useEffect, useMemo, useState } from 'react';
import {
  CheckSquare,
  Cloud,
  Download,
  File as FileIcon,
  FileText,
  Folder,
  HardDrive,
  Loader2,
  LogIn,
  LogOut,
  Play,
  Plus,
  ShieldCheck,
  Square,
  Trash2,
  Users,
  X,
} from 'lucide-react';
import { useRemoteBrowser } from '../../hooks/useRemoteBrowser';
import { fluxClient, isTauriRuntime } from '../../ipc/client';
import type { GdriveStatus, RcloneDriveStatus, RemoteBrowseItem } from '../../ipc/types';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { formatBytes } from '../../utils/format';
import { RemoteSortSearchBar } from '../common/RemoteSortSearchBar';
import { LocalUploadPanel } from './LocalUploadPanel';

interface BreadcrumbNode {
  id: string;
  name: string;
}

interface GoogleDriveModalProps {
  open: boolean;
  onClose: () => void;
}

function formatEpochShort(ms?: number | null, fallback?: string | null): string {
  if (ms && ms > 0) {
    return new Date(ms).toLocaleDateString();
  }
  if (fallback) {
    const parsed = Date.parse(fallback);
    if (!Number.isNaN(parsed)) {
      return new Date(parsed).toLocaleDateString();
    }
    return fallback;
  }
  return '';
}

export const GoogleDriveModal: React.FC<GoogleDriveModalProps> = ({ open, onClose }) => {
  const showToast = useDownloadStore((s) => s.showToast);
  const setWebdavOpen = useDownloadStore((s) => s.setWebdavOpen);
  const setCloudExplorerOpen = useDownloadStore((s) => s.setCloudExplorerOpen);
  const setCloudSafetyOpen = useDownloadStore((s) => s.setCloudSafetyOpen);
  const [authMode, setAuthMode] = useState<'rclone' | 'custom'>('rclone');
  const [addingAccount, setAddingAccount] = useState(false);
  const [rcloneStatus, setRcloneStatus] = useState<RcloneDriveStatus | null>(null);
  const [rcloneBusy, setRcloneBusy] = useState(false);

  const [status, setStatus] = useState<GdriveStatus | null>(null);
  const [clientId, setClientId] = useState('');
  const [clientSecret, setClientSecret] = useState('');
  const [loggingIn, setLoggingIn] = useState(false);

  const [breadcrumbs, setBreadcrumbs] = useState<BreadcrumbNode[]>([
    { id: 'root', name: '我的雲端硬碟' },
  ]);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [exportFormatsById, setExportFormatsById] = useState<Record<string, string>>({});
  const [downloading, setDownloading] = useState(false);
  const [uploading, setUploading] = useState(false);
  const [rcloneUploadDir, setRcloneUploadDir] = useState('/FluxGet');
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const activeAccountId = status?.activeAccountId ?? undefined;

  const browser = useRemoteBrowser({
    targetKind: 'gdrive',
    profileId: activeAccountId ?? null,
    initialPath: 'root',
    pageSize: 100,
    autoLoad: false,
  });

  const currentFolder = breadcrumbs[breadcrumbs.length - 1];
  const { loadInitial: loadBrowserInitial } = browser;

  useEffect(() => {
    if (!open) return;
    setError(null);
    setNotice(null);
    setSelectedIds([]);
    setAddingAccount(false);
    void fluxClient
      .rcloneStatus()
      .then(setRcloneStatus)
      .catch(() => {});
    void fluxClient
      .gdriveStatus()
      .then((st) => {
        setStatus(st);
        if (st.signedIn) {
          setAuthMode('custom');
        }
        if (st.clientId) setClientId((prev) => prev || st.clientId);
        if (st.signedIn) {
          void loadBrowserInitial(false, {
            profileId: st.activeAccountId ?? null,
            folderIdOrPath: 'root',
          });
        }
      })
      .catch((e) => setError(e instanceof Error ? e.message : String(e)));
  }, [open, loadBrowserInitial]);

  const selectableFiles = useMemo(
    () => browser.items.filter((f) => !f.isFolder),
    [browser.items],
  );

  if (!open) return null;

  const navigateFolder = (id: string, name?: string) => {
    setSelectedIds([]);
    if (name) {
      setBreadcrumbs((prev) => [...prev, { id, name }]);
    }
    void browser.navigateTo(id);
  };

  const handleLogin = async (e: React.FormEvent) => {
    e.preventDefault();
    setLoggingIn(true);
    setError(null);
    try {
      const st = await fluxClient.gdriveLogin(clientId, clientSecret || undefined);
      setStatus(st);
      setAddingAccount(false);
      if (st.signedIn) {
        setBreadcrumbs([{ id: 'root', name: '我的雲端硬碟' }]);
        await browser.loadInitial(true, {
          profileId: st.activeAccountId ?? null,
          folderIdOrPath: 'root',
        });
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoggingIn(false);
    }
  };

  const handleSwitchAccount = async (accountId: string) => {
    setError(null);
    setNotice(null);
    try {
      const st = await fluxClient.gdriveSwitchAccount(accountId);
      setStatus(st);
      setBreadcrumbs([{ id: 'root', name: '我的雲端硬碟' }]);
      setSelectedIds([]);
      await browser.loadInitial(false, {
        profileId: st.activeAccountId ?? accountId,
        folderIdOrPath: 'root',
      });
      showToast(`已切換至 Google 帳號：${st.email ?? accountId}`, 'success');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleRemoveAccount = async (accountId: string) => {
    setError(null);
    setNotice(null);
    try {
      const st = await fluxClient.gdriveRemoveAccount(accountId);
      setStatus(st);
      setBreadcrumbs([{ id: 'root', name: '我的雲端硬碟' }]);
      setSelectedIds([]);
      if (st.signedIn) {
        await browser.loadInitial(false, {
          profileId: st.activeAccountId ?? null,
          folderIdOrPath: 'root',
        });
      } else {
        browser.setItems([]);
      }
      showToast('已移除 Google Drive 帳號', 'info');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleLogout = async () => {
    const st = await fluxClient.gdriveLogout();
    setStatus(st);
    browser.setItems([]);
    setSelectedIds([]);
  };

  const toggleSelect = (id: string) => {
    setSelectedIds((prev) =>
      prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id],
    );
  };

  const allSelected =
    selectableFiles.length > 0 && selectableFiles.every((f) => selectedIds.includes(f.id));

  const handleToggleAll = () => {
    if (allSelected) setSelectedIds([]);
    else setSelectedIds(selectableFiles.map((f) => f.id));
  };

  const getItemExportFormat = (item: RemoteBrowseItem): string | undefined => {
    if (!item.isGoogleDoc) return undefined;
    return exportFormatsById[item.id] ?? item.exportFormats?.[0]?.format ?? 'pdf';
  };

  const handleDownloadSingle = async (item: RemoteBrowseItem) => {
    setError(null);
    setNotice(null);
    try {
      const exportFmt = getItemExportFormat(item);
      await fluxClient.gdriveDownloadFile(
        item.id,
        item.isGoogleDoc ? 1 : 16,
        undefined,
        exportFmt,
        activeAccountId,
      );
      const label = exportFmt ? `${item.name}.${exportFmt}` : item.name;
      const msg = `已加入多線程下載佇列：${label}`;
      setNotice(msg);
      showToast(msg, 'success');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleDownloadSelected = async () => {
    if (selectedIds.length === 0) return;
    setDownloading(true);
    setError(null);
    setNotice(null);
    try {
      const byId = new Map(browser.items.map((it) => [it.id, it]));
      let count = 0;
      for (const fid of selectedIds) {
        const item = byId.get(fid);
        const exportFmt = item ? getItemExportFormat(item) : undefined;
        await fluxClient.gdriveDownloadFile(
          fid,
          item?.isGoogleDoc ? 1 : 16,
          undefined,
          exportFmt,
          activeAccountId,
        );
        count++;
      }
      setNotice(`已成功將 ${count} 個 Google Drive 檔案加入多線程高速下載佇列！`);
      setSelectedIds([]);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setDownloading(false);
    }
  };

  const activeError = error || browser.error;

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(840px, 96vw)' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <Cloud size={18} style={{ color: 'var(--accent-primary)' }} />
            <h2>Google Drive 雲端硬碟高速直連中樞</h2>
          </div>
          <button type="button" className="btn btn-icon btn-ghost" onClick={onClose}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body">
          {!isTauriRuntime() && (
            <div className="alert-banner warning">
              Google OAuth 登入與 Drive API 直連僅支援於 FluxGet 桌面版 (.exe) 執行。
            </div>
          )}

          {activeError && <div className="alert-banner danger">{activeError}</div>}
          {notice && <div className="alert-banner info">{notice}</div>}

          <div
            className="alert-banner warning"
            style={{ justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: '8px' }}
          >
            <span style={{ fontSize: '12px' }}>
              ⚠️ <strong>配額與防限流提醒：</strong>Google Drive 每日上傳上限 <strong>750 GB</strong>、下載約 10 TB；多線程建議設 <strong>4～8 線程</strong>以免觸發 HTTP 403/429 鎖定。
            </span>
            <button
              type="button"
              className="btn"
              style={{ height: '25px', fontSize: '11.5px', flexShrink: 0 }}
              onClick={() => setCloudSafetyOpen(true)}
            >
              查看完整安全規則
            </button>
          </div>

          {!status?.signedIn ? (
            <div style={{ display: 'grid', gap: '12px' }}>
              <div className="segmented-switch" role="group" aria-label="Google Drive 連線模式">
                <button
                  type="button"
                  className={`segmented-btn ${authMode === 'rclone' ? 'active' : ''}`}
                  onClick={() => {
                    setAuthMode('rclone');
                    setError(null);
                  }}
                >
                  🚀 Rclone 一鍵免設定登入（推薦）
                </button>
                <button
                  type="button"
                  className={`segmented-btn ${authMode === 'custom' ? 'active' : ''}`}
                  onClick={() => {
                    setAuthMode('custom');
                    setError(null);
                  }}
                >
                  🔑 自訂 Google Cloud Client ID
                </button>
              </div>

              {authMode === 'rclone' ? (
                <div style={{ display: 'grid', gap: '12px' }}>
                  <div className="panel-box" style={{ fontSize: '12.5px', lineHeight: 1.6 }}>
                    <div style={{ fontWeight: 600, marginBottom: '4px', color: 'var(--text-primary)' }}>
                      免申請 API 金鑰，直接用自己的 Google 帳號登入！
                    </div>
                    <div style={{ color: 'var(--text-secondary)' }}>
                      • 透過開源 <strong>Rclone</strong> 內建 OAuth 在瀏覽器登入您的 Google 帳號，不需碰 Google Cloud 後台。<br />
                      • 自動於本機 <code>127.0.0.1</code> 開啟「<strong>我的雲端硬碟</strong>」與「<strong>與我共用 (Shared with me)</strong>」雙 WebDAV 通道。<br />
                      • 內建 <code>--tpslimit 8</code> 防限流保護與 <code>--drive-skip-gdocs</code>，可直接多線程下載與上傳。
                    </div>
                  </div>

                  <div className="panel-box" style={{ display: 'grid', gap: '10px', fontSize: '12.5px' }}>
                    <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
                      <div>
                        <strong>1. Rclone 核心：</strong>
                        {rcloneStatus?.installed ? (
                          <span style={{ color: 'var(--status-success)' }}>
                            已就緒 ({rcloneStatus.version ?? 'rclone.exe'})
                          </span>
                        ) : (
                          <span style={{ color: 'var(--text-muted)' }}>尚未安裝</span>
                        )}
                      </div>
                      <button
                        type="button"
                        className="btn"
                        disabled={rcloneBusy}
                        onClick={() => {
                          setRcloneBusy(true);
                          setError(null);
                          setNotice(null);
                          void fluxClient
                            .rcloneInstall()
                            .then((st) => {
                              setRcloneStatus(st);
                              setNotice('Rclone 核心安裝完成！請接著點選「一鍵登入 Google 帳號」。');
                            })
                            .catch((e) => setError(e instanceof Error ? e.message : String(e)))
                            .finally(() => setRcloneBusy(false));
                        }}
                      >
                        {rcloneBusy ? <Loader2 size={13} /> : <Download size={13} />}
                        {rcloneStatus?.installed ? '更新 / 重新安裝 Rclone' : '一鍵安裝 Rclone'}
                      </button>
                    </div>

                    <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
                      <div>
                        <strong>2. Google 帳號授權：</strong>
                        {rcloneStatus?.authorized ? (
                          <span style={{ color: 'var(--status-success)' }}>已完成授權</span>
                        ) : (
                          <span style={{ color: 'var(--text-muted)' }}>尚未登入</span>
                        )}
                      </div>
                      <div style={{ display: 'flex', gap: '6px' }}>
                        <button
                          type="button"
                          className="btn btn-primary"
                          disabled={rcloneBusy || !rcloneStatus?.installed}
                          onClick={() => {
                            setRcloneBusy(true);
                            setError(null);
                            setNotice(null);
                            void fluxClient
                              .rcloneAuthorize()
                              .then((st) => {
                                setRcloneStatus(st);
                                setNotice('Google 帳號授權成功，已自動啟動本地安全 WebDAV 雙通道！');
                              })
                              .catch((e) => setError(e instanceof Error ? e.message : String(e)))
                              .finally(() => setRcloneBusy(false));
                          }}
                        >
                          {rcloneBusy ? <Loader2 size={13} /> : <LogIn size={13} />}
                          {rcloneStatus?.authorized ? '重新授權 Google 帳號' : '一鍵登入 Google 帳號'}
                        </button>
                        {rcloneStatus?.authorized && (
                          <button
                            type="button"
                            className="btn btn-danger-soft"
                            disabled={rcloneBusy}
                            onClick={() => {
                              setRcloneBusy(true);
                              void fluxClient
                                .rcloneLogout()
                                .then((st) => {
                                  setRcloneStatus(st);
                                  setNotice('已登出 Rclone Google 帳號並移除本地橋接設定');
                                })
                                .catch((e) => setError(e instanceof Error ? e.message : String(e)))
                                .finally(() => setRcloneBusy(false));
                            }}
                          >
                            <LogOut size={13} /> 登出
                          </button>
                        )}
                      </div>
                    </div>

                    <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
                      <div>
                        <strong>3. 本機 WebDAV 雙通道：</strong>
                        {rcloneStatus?.running ? (
                          <span style={{ color: 'var(--status-success)' }}>
                            運作中 (:{rcloneStatus.myDrivePort} / :{rcloneStatus.sharedPort})
                          </span>
                        ) : (
                          <span style={{ color: 'var(--text-muted)' }}>未啟動</span>
                        )}
                      </div>
                      {rcloneStatus?.running ? (
                        <button
                          type="button"
                          className="btn"
                          disabled={rcloneBusy}
                          onClick={() => {
                            setRcloneBusy(true);
                            void fluxClient
                              .rcloneStop()
                              .then(setRcloneStatus)
                              .finally(() => setRcloneBusy(false));
                          }}
                        >
                          <Square size={12} /> 停止橋接
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="btn"
                          disabled={rcloneBusy || !rcloneStatus?.authorized}
                          onClick={() => {
                            setRcloneBusy(true);
                            setError(null);
                            void fluxClient
                              .rcloneStart()
                              .then((st) => {
                                setRcloneStatus(st);
                                setNotice('WebDAV 雙通道已啟動，請點下方按鈕開始瀏覽與下載！');
                              })
                              .catch((e) => setError(e instanceof Error ? e.message : String(e)))
                              .finally(() => setRcloneBusy(false));
                          }}
                        >
                          <Play size={12} /> 啟動 WebDAV 通道
                        </button>
                      )}
                    </div>
                  </div>

                  {rcloneStatus?.running && (
                    <div style={{ display: 'flex', gap: '10px', flexWrap: 'wrap' }}>
                      <button
                        type="button"
                        className="btn btn-primary"
                        style={{ flex: 1, minWidth: '200px' }}
                        onClick={() => {
                          onClose();
                          setWebdavOpen(true, rcloneStatus.myDriveProfileId);
                        }}
                      >
                        <HardDrive size={14} /> 瀏覽「我的雲端硬碟」並下載
                      </button>
                      <button
                        type="button"
                        className="btn"
                        style={{ flex: 1, minWidth: '200px' }}
                        onClick={() => {
                          onClose();
                          setWebdavOpen(true, rcloneStatus.sharedProfileId);
                        }}
                      >
                        <Users size={14} /> 瀏覽「與我共用的項目」
                      </button>
                    </div>
                  )}

                  {rcloneStatus?.authorized && (
                    <div style={{ display: 'grid', gap: '8px' }}>
                      <div style={{ display: 'flex', alignItems: 'center', gap: '8px', fontSize: '12px' }}>
                        <span style={{ color: 'var(--text-secondary)', whiteSpace: 'nowrap' }}>
                          我的雲端硬碟上傳路徑：
                        </span>
                        <input
                          type="text"
                          className="input-control mono"
                          value={rcloneUploadDir}
                          onChange={(e) => setRcloneUploadDir(e.target.value)}
                          placeholder="/FluxGet"
                        />
                      </div>
                      <LocalUploadPanel
                        open={open && authMode === 'rclone' && !status?.signedIn}
                        targetLabel={`我的雲端硬碟 (${rcloneUploadDir || '/'})`}
                        uploading={uploading}
                        defaultConcurrency={4}
                        onUploadPaths={async (paths, concurrency, overwrite) => {
                          setUploading(true);
                          setError(null);
                          setNotice(null);
                          try {
                            const res = await fluxClient.webdavUploadPaths(
                              rcloneStatus.myDriveProfileId,
                              rcloneUploadDir || '/',
                              paths,
                              concurrency,
                              overwrite,
                            );
                            const summary = `Google Drive 多線程上傳完成：成功 ${res.uploaded} 檔、略過 ${res.skipped} 檔、失敗 ${res.failed} 檔`;
                            if (res.failed > 0 && res.errors.length > 0) {
                              setError(`${summary}（${res.errors[0]}）`);
                            } else {
                              setNotice(summary);
                              showToast(summary, 'success');
                            }
                            const refreshed = await fluxClient.rcloneStatus();
                            setRcloneStatus(refreshed);
                          } catch (err) {
                            setError(err instanceof Error ? err.message : String(err));
                          } finally {
                            setUploading(false);
                          }
                        }}
                      />
                    </div>
                  )}
                </div>
              ) : (
                <form onSubmit={(e) => void handleLogin(e)} style={{ display: 'grid', gap: '12px' }}>
                  <div className="panel-box" style={{ fontSize: '12.5px', lineHeight: 1.6 }}>
                    <div style={{ fontWeight: 600, marginBottom: '4px', color: 'var(--text-primary)' }}>
                      為什麼要用 Google Drive API 直連登入？
                    </div>
                    <div style={{ color: 'var(--text-secondary)' }}>
                      • 告別網頁版「超過 100MB 無法掃描病毒」確認頁與資料夾打包卡死。<br />
                      • 直接走官方 <code>alt=media</code> + <code>Range</code> 通道跑滿 16～64 線程並自動比對 SHA-256 / MD5 校驗碼。<br />
                      • 採用本機 Loopback <strong>OAuth 2.0 PKCE</strong> 安全授權，您的帳號憑證僅存放於本機 <code>%LOCALAPPDATA%\FluxGet</code>。
                    </div>
                  </div>

                  <div className="form-field">
                    <label>Google Cloud OAuth 2.0 桌面應用程式 Client ID</label>
                    <input
                      type="text"
                      required
                      placeholder="xxxxxxxxxxxx-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx.apps.googleusercontent.com"
                      value={clientId}
                      onChange={(e) => setClientId(e.target.value)}
                      className="input-control mono"
                    />
                  </div>

                  <div className="form-field">
                    <label>Client Secret（若您建立的是 Google 桌面應用程式類型且有提供，請一併填入）</label>
                    <input
                      type="password"
                      placeholder="GOCSPX-..."
                      value={clientSecret}
                      onChange={(e) => setClientSecret(e.target.value)}
                      className="input-control mono"
                    />
                  </div>

                  <div style={{ display: 'flex', justifyContent: 'flex-end', gap: '8px' }}>
                    <button type="button" className="btn" onClick={onClose}>
                      關閉
                    </button>
                    <button type="submit" className="btn btn-primary" disabled={loggingIn}>
                      {loggingIn ? <Loader2 size={14} /> : <LogIn size={14} />}
                      {loggingIn ? '請在瀏覽器完成授權...' : '使用 Google 帳號安全登入'}
                    </button>
                  </div>
                </form>
              )}
            </div>
          ) : (
            <>
              <div
                className="panel-box"
                style={{
                  display: 'grid',
                  gap: '8px',
                }}
              >
                <div
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: '10px',
                    flexWrap: 'wrap',
                  }}
                >
                  <div style={{ fontSize: '12.5px' }}>
                    <div style={{ fontWeight: 600 }}>
                      {status.displayName ?? 'Google 使用者'}{' '}
                      <span style={{ color: 'var(--text-muted)', fontWeight: 400 }}>
                        ({status.email})
                      </span>
                    </div>
                    {status.storageLimit && status.storageUsage !== null && (
                      <div className="num-tabular" style={{ fontSize: '11.5px', color: 'var(--text-secondary)' }}>
                        雲端空間已用：{formatBytes(status.storageUsage)} / {formatBytes(status.storageLimit)}
                      </div>
                    )}
                  </div>

                  <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexWrap: 'wrap' }}>
                    <button
                      type="button"
                      className="btn"
                      style={{ height: '28px', fontSize: '11.5px' }}
                      onClick={() => {
                        onClose();
                        setCloudExplorerOpen(true);
                      }}
                    >
                      <HardDrive size={12} /> 統一雲端總管
                    </button>
                    <button
                      type="button"
                      className="btn"
                      style={{ height: '28px', fontSize: '11.5px' }}
                      onClick={() => setAddingAccount((v) => !v)}
                    >
                      <Plus size={12} /> 新增帳號
                    </button>
                    {activeAccountId && (
                      <button
                        type="button"
                        className="btn btn-danger-soft"
                        style={{ height: '28px', fontSize: '11.5px' }}
                        onClick={() => void handleRemoveAccount(activeAccountId)}
                        title="移除目前帳號"
                      >
                        <Trash2 size={12} /> 移除此帳號
                      </button>
                    )}
                    <button
                      type="button"
                      className="btn btn-danger-soft"
                      style={{ height: '28px', fontSize: '11.5px' }}
                      onClick={() => void handleLogout()}
                    >
                      <LogOut size={12} /> 全部登出
                    </button>
                  </div>
                </div>

                {(status.accounts ?? []).length > 1 && (
                  <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexWrap: 'wrap', paddingTop: '4px', borderTop: '1px solid var(--border-subtle)' }}>
                    <span style={{ fontSize: '11.5px', color: 'var(--text-muted)' }}>切換已登入帳號：</span>
                    {(status.accounts ?? []).map((acc) => (
                      <button
                        key={acc.id}
                        type="button"
                        className={`btn ${acc.isActive ? 'btn-primary' : ''}`}
                        style={{ height: '25px', fontSize: '11.5px', padding: '0 9px' }}
                        onClick={() => void handleSwitchAccount(acc.id)}
                      >
                        {acc.email || acc.displayName || acc.id}
                      </button>
                    ))}
                  </div>
                )}

                {addingAccount && (
                  <form
                    onSubmit={(e) => void handleLogin(e)}
                    style={{
                      display: 'grid',
                      gap: '8px',
                      paddingTop: '8px',
                      borderTop: '1px solid var(--border-subtle)',
                    }}
                  >
                    <div className="form-row-2">
                      <div className="form-field" style={{ marginBottom: 0 }}>
                        <label>Client ID</label>
                        <input
                          type="text"
                          required
                          value={clientId}
                          onChange={(e) => setClientId(e.target.value)}
                          className="input-control mono"
                        />
                      </div>
                      <div className="form-field" style={{ marginBottom: 0 }}>
                        <label>Client Secret (選填)</label>
                        <input
                          type="password"
                          value={clientSecret}
                          onChange={(e) => setClientSecret(e.target.value)}
                          className="input-control mono"
                        />
                      </div>
                    </div>
                    <div style={{ display: 'flex', justifyContent: 'flex-end', gap: '6px' }}>
                      <button type="button" className="btn" onClick={() => setAddingAccount(false)}>
                        取消
                      </button>
                      <button type="submit" className="btn btn-primary" disabled={loggingIn}>
                        {loggingIn ? <Loader2 size={13} /> : <LogIn size={13} />}
                        {loggingIn ? '授權中...' : '登入並加入帳號'}
                      </button>
                    </div>
                  </form>
                )}
              </div>

              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
                  <button
                    type="button"
                    className={`btn ${breadcrumbs[0]?.id === 'root' ? 'btn-primary' : ''}`}
                    style={{ height: '28px', fontSize: '12px' }}
                    onClick={() => {
                      setBreadcrumbs([{ id: 'root', name: '我的雲端硬碟' }]);
                      navigateFolder('root');
                    }}
                  >
                    📂 我的雲端硬碟
                  </button>
                  <button
                    type="button"
                    className={`btn ${breadcrumbs[0]?.id === 'sharedWithMe' ? 'btn-primary' : ''}`}
                    style={{ height: '28px', fontSize: '12px' }}
                    onClick={() => {
                      setBreadcrumbs([{ id: 'sharedWithMe', name: '與我共用的項目' }]);
                      navigateFolder('sharedWithMe');
                    }}
                  >
                    👥 與我共用的項目
                  </button>
                </div>

                <div style={{ display: 'flex', alignItems: 'center', gap: '4px', flexWrap: 'wrap', fontSize: '12.5px' }}>
                  {breadcrumbs.map((b, idx) => (
                    <React.Fragment key={b.id}>
                      {idx > 0 && <span style={{ color: 'var(--text-muted)' }}>/</span>}
                      <button
                        type="button"
                        className="btn btn-ghost"
                        style={{ height: '26px', padding: '0 8px', fontSize: '12px' }}
                        onClick={() => {
                          const next = breadcrumbs.slice(0, idx + 1);
                          setBreadcrumbs(next);
                          navigateFolder(b.id);
                        }}
                      >
                        {b.name}
                      </button>
                    </React.Fragment>
                  ))}
                </div>
              </div>

              <RemoteSortSearchBar
                allowScopes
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

              <div
                style={{
                  border: '1px solid var(--border-subtle)',
                  borderRadius: '10px',
                  maxHeight: '320px',
                  overflowY: 'auto',
                  background: 'var(--bg-sidebar)',
                }}
              >
                {browser.loading ? (
                  <div style={{ padding: '32px', textAlign: 'center', color: 'var(--text-muted)' }}>
                    <Loader2 size={18} /> 正在讀取 Google Drive 檔案清單...
                  </div>
                ) : browser.items.length === 0 ? (
                  <div style={{ padding: '32px', textAlign: 'center', color: 'var(--text-muted)' }}>
                    沒有符合條件的檔案或資料夾。
                  </div>
                ) : (
                  browser.items.map((item) => {
                    const exportOptions = item.exportFormats ?? [];
                    const selectedExport = getItemExportFormat(item);
                    const dateStr = formatEpochShort(item.modifiedEpochMs, item.modifiedTime);
                    return (
                      <div
                        key={item.id}
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'space-between',
                          gap: '10px',
                          padding: '8px 12px',
                          borderBottom: '1px solid var(--border-subtle)',
                          cursor: item.isFolder ? 'pointer' : 'default',
                        }}
                        onDoubleClick={() => {
                          if (item.isFolder) {
                            navigateFolder(item.id, item.name);
                          }
                        }}
                      >
                        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', minWidth: 0, flex: 1 }}>
                          {item.isFolder ? (
                            <Folder size={16} style={{ color: 'var(--status-warning)', flexShrink: 0 }} />
                          ) : (
                            <input
                              type="checkbox"
                              checked={selectedIds.includes(item.id)}
                              onChange={() => toggleSelect(item.id)}
                              className="task-checkbox"
                            />
                          )}
                          {!item.isFolder && (
                            item.isGoogleDoc ? (
                              <FileText size={15} style={{ color: 'var(--status-warning)', flexShrink: 0 }} />
                            ) : (
                              <FileIcon size={15} style={{ color: 'var(--accent-text)', flexShrink: 0 }} />
                            )
                          )}
                          <span
                            style={{
                              overflow: 'hidden',
                              textOverflow: 'ellipsis',
                              whiteSpace: 'nowrap',
                              fontSize: '13px',
                              fontWeight: item.isFolder ? 600 : 400,
                            }}
                            title={item.path || item.name}
                          >
                            {item.name}
                          </span>
                          {item.isGoogleDoc && (
                            <span className="badge badge-warning">Google 文件</span>
                          )}
                          {item.sha256Checksum && (
                            <span className="badge badge-success" title="具備官方 SHA-256 校驗碼">
                              <ShieldCheck size={10} /> SHA-256
                            </span>
                          )}
                          {!item.sha256Checksum && item.md5Checksum && (
                            <span className="badge badge-accent" title="具備官方 MD5 校驗碼">
                              <ShieldCheck size={10} /> MD5
                            </span>
                          )}
                        </div>

                        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexShrink: 0 }}>
                          {item.isGoogleDoc && exportOptions.length > 0 && (
                            <select
                              aria-label={`選擇 ${item.name} 匯出格式`}
                              className="select-control"
                              style={{ width: 'auto', minHeight: '26px', height: '26px', padding: '0 6px', fontSize: '11.5px' }}
                              value={selectedExport}
                              onChange={(e) =>
                                setExportFormatsById((prev) => ({
                                  ...prev,
                                  [item.id]: e.target.value,
                                }))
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
                            <span className="num-tabular" style={{ fontSize: '12px', color: 'var(--text-secondary)' }}>
                              {formatBytes(item.size)}
                            </span>
                          )}
                          {dateStr && (
                            <span className="num-tabular" style={{ fontSize: '11px', color: 'var(--text-muted)' }}>
                              {dateStr}
                            </span>
                          )}
                          {item.isFolder ? (
                            <button
                              type="button"
                              className="btn"
                              style={{ height: '26px', fontSize: '11.5px' }}
                              onClick={() => navigateFolder(item.id, item.name)}
                            >
                              進入資料夾
                            </button>
                          ) : (
                            <button
                              type="button"
                              className="btn btn-primary"
                              style={{ height: '26px', fontSize: '11.5px' }}
                              onClick={() => void handleDownloadSingle(item)}
                            >
                              <Download size={12} /> {item.isGoogleDoc ? '匯出下載' : '下載'}
                            </button>
                          )}
                        </div>
                      </div>
                    );
                  })
                )}
              </div>

              {browser.hasMore && (
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'center', gap: '8px' }}>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '28px', fontSize: '12px' }}
                    disabled={browser.loadingMore}
                    onClick={() => void browser.loadMore()}
                  >
                    {browser.loadingMore ? <Loader2 size={13} /> : null}
                    載入更多 (Load More)
                  </button>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '28px', fontSize: '12px' }}
                    disabled={browser.loadingAll}
                    onClick={() => void browser.loadAll()}
                  >
                    {browser.loadingAll ? '載入全部中...' : '載入全部 (Load All)'}
                  </button>
                </div>
              )}

              <LocalUploadPanel
                open={open && Boolean(status?.signedIn)}
                targetLabel={`Google Drive (${currentFolder.name})`}
                uploading={uploading}
                defaultConcurrency={4}
                onUploadPaths={async (paths, concurrency, overwrite) => {
                  setUploading(true);
                  setError(null);
                  setNotice(null);
                  try {
                    const res = await fluxClient.gdriveUploadPaths(
                      paths,
                      currentFolder.id === 'root' ? undefined : currentFolder.id,
                      concurrency,
                      overwrite,
                      activeAccountId,
                    );
                    const summary = `Google Drive 多線程上傳完成：成功 ${res.uploaded} 檔、略過 ${res.skipped} 檔、失敗 ${res.failed} 檔`;
                    if (res.failed > 0 && res.errors.length > 0) {
                      setError(`${summary}（${res.errors[0]}）`);
                    } else {
                      setNotice(summary);
                      showToast(summary, 'success');
                    }
                    await browser.loadInitial(true);
                  } catch (err) {
                    setError(err instanceof Error ? err.message : String(err));
                  } finally {
                    setUploading(false);
                  }
                }}
              />
            </>
          )}
        </div>

        {status?.signedIn && (
          <div className="modal-footer" style={{ justifyContent: 'space-between' }}>
            <button
              type="button"
              className="btn"
              onClick={handleToggleAll}
              disabled={selectableFiles.length === 0}
            >
              <CheckSquare size={13} /> {allSelected ? '取消全選' : `全選檔案 (${selectableFiles.length})`}
            </button>
            <div style={{ display: 'flex', gap: '8px' }}>
              <button type="button" className="btn" onClick={onClose}>
                關閉
              </button>
              <button
                type="button"
                className="btn btn-primary"
                disabled={selectedIds.length === 0 || downloading}
                onClick={() => void handleDownloadSelected()}
              >
                {downloading ? <Loader2 size={14} /> : <Download size={14} />}
                多線程高速下載所選 ({selectedIds.length})
              </button>
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
