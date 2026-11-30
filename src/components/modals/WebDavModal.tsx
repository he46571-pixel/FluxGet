import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  CheckSquare,
  Download,
  Edit2,
  File as FileIcon,
  Folder,
  HardDrive,
  Loader2,
  Plus,
  Server,
  ShieldCheck,
  Trash2,
  Upload,
  Wifi,
  X,
} from 'lucide-react';
import { useRemoteBrowser } from '../../hooks/useRemoteBrowser';
import { fluxClient, isTauriRuntime } from '../../ipc/client';
import type {
  RemoteBrowseItem,
  WebDavProfile,
  WebDavUploadProgress,
} from '../../ipc/types';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { formatBytes, formatSpeed } from '../../utils/format';
import { RemoteSortSearchBar } from '../common/RemoteSortSearchBar';
import { LocalUploadPanel } from './LocalUploadPanel';

interface WebDavModalProps {
  open: boolean;
  onClose: () => void;
}

const EMPTY_PROFILE: WebDavProfile = {
  id: '',
  name: '',
  baseUrl: '',
  username: '',
  password: '',
  allowInsecureTls: false,
};

function formatEntryDate(item: RemoteBrowseItem): string {
  if (item.modifiedEpochMs && item.modifiedEpochMs > 0) {
    return new Date(item.modifiedEpochMs).toLocaleString();
  }
  return item.modifiedTime ?? '';
}

export const WebDavModal: React.FC<WebDavModalProps> = ({ open, onClose }) => {
  const tasks = useDownloadStore((s) => s.tasks);
  const showToast = useDownloadStore((s) => s.showToast);
  const webdavPresetProfileId = useDownloadStore((s) => s.webdavPresetProfileId);
  const setCloudSafetyOpen = useDownloadStore((s) => s.setCloudSafetyOpen);

  const [profiles, setProfiles] = useState<WebDavProfile[]>([]);
  const [activeProfileId, setActiveProfileId] = useState<string>('');
  const [editing, setEditing] = useState(false);
  const [form, setForm] = useState<WebDavProfile>(EMPTY_PROFILE);
  const [testing, setTesting] = useState(false);
  const [saving, setSaving] = useState(false);

  const [selectedPaths, setSelectedPaths] = useState<string[]>([]);
  const [downloading, setDownloading] = useState(false);

  const [uploadTaskId, setUploadTaskId] = useState('');
  const [uploading, setUploading] = useState(false);
  const [uploadProgress, setUploadProgress] = useState<WebDavUploadProgress | null>(null);

  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const browser = useRemoteBrowser({
    targetKind: 'webdav',
    profileId: activeProfileId || null,
    initialPath: '/',
    pageSize: 200,
    autoLoad: false,
  });
  const { loadInitial: loadBrowserInitial, setItems: setBrowserItems } = browser;

  useEffect(() => {
    if (!open || !uploading) {
      setUploadProgress(null);
      return;
    }
    let cancelled = false;
    const poll = () => {
      void fluxClient
        .getWebdavUploadProgress()
        .then((p) => {
          if (!cancelled) setUploadProgress(p);
        })
        .catch(() => {});
    };
    poll();
    const timer = window.setInterval(poll, 250);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [open, uploading]);

  const activeProfileIdRef = useRef(activeProfileId);
  useEffect(() => {
    activeProfileIdRef.current = activeProfileId;
  }, [activeProfileId]);

  const loadDir = useCallback(
    async (profileId: string, relPath: string, forceRefresh = false) => {
      if (!profileId) return;
      setSelectedPaths([]);
      await loadBrowserInitial(forceRefresh, {
        targetKind: 'webdav',
        profileId,
        folderIdOrPath: relPath || '/',
      });
    },
    [loadBrowserInitial],
  );

  useEffect(() => {
    if (!open) return;
    setError(null);
    setNotice(null);
    setSelectedPaths([]);
    void fluxClient
      .webdavListProfiles()
      .then((list) => {
        setProfiles(list);
        if (list.length > 0) {
          const prevId = webdavPresetProfileId || activeProfileIdRef.current;
          const targetId = list.some((p) => p.id === prevId) ? prevId : list[0].id;
          setActiveProfileId(targetId);
          setEditing(false);
          void loadDir(targetId, '/');
        } else {
          setActiveProfileId('');
          setBrowserItems([]);
          setForm(EMPTY_PROFILE);
          setEditing(true);
        }
      })
      .catch((e) => setError(e instanceof Error ? e.message : String(e)));
  }, [open, loadDir, webdavPresetProfileId, setBrowserItems]);

  const activeProfile = useMemo(
    () => profiles.find((p) => p.id === activeProfileId) ?? null,
    [profiles, activeProfileId],
  );

  const currentPath = browser.currentPath || '/';

  const breadcrumbs = useMemo(() => {
    const parts = currentPath.split('/').filter(Boolean);
    const nodes: Array<{ label: string; path: string }> = [{ label: '根目錄 (/)', path: '/' }];
    let acc = '';
    for (const part of parts) {
      acc += `/${part}`;
      nodes.push({ label: part, path: acc });
    }
    return nodes;
  }, [currentPath]);

  const selectableFiles = useMemo(
    () => browser.items.filter((e) => !e.isFolder),
    [browser.items],
  );

  const completedTasks = useMemo(
    () => tasks.filter((t) => t.status === 'completed'),
    [tasks],
  );

  const effectiveUploadTaskId = completedTasks.some((t) => t.id === uploadTaskId)
    ? uploadTaskId
    : (completedTasks[0]?.id ?? '');

  const handleUploadLocalPaths = useCallback(
    async (paths: string[], concurrency: number, overwrite: boolean) => {
      if (!activeProfileId || paths.length === 0) return;
      setUploading(true);
      setError(null);
      setNotice(null);
      try {
        const res = await fluxClient.webdavUploadPaths(
          activeProfileId,
          currentPath,
          paths,
          concurrency,
          overwrite,
        );
        const summary = `多線程上傳完成：成功 ${res.uploaded} 檔、略過 ${res.skipped} 檔、失敗 ${res.failed} 檔`;
        if (res.failed > 0 && res.errors.length > 0) {
          setError(`${summary}（${res.errors[0]}）`);
        } else {
          setNotice(summary);
          showToast(summary, 'success');
        }
        await loadDir(activeProfileId, currentPath, true);
      } catch (err) {
        setError(err instanceof Error ? err.message : String(err));
      } finally {
        setUploading(false);
      }
    },
    [activeProfileId, currentPath, loadDir, showToast],
  );

  if (!open) return null;

  const allSelected =
    selectableFiles.length > 0 &&
    selectableFiles.every((f) => selectedPaths.includes(f.path));

  const handleToggleAll = () => {
    if (allSelected) {
      setSelectedPaths([]);
    } else {
      setSelectedPaths(selectableFiles.map((f) => f.path));
    }
  };

  const toggleSelect = (path: string) => {
    setSelectedPaths((prev) =>
      prev.includes(path) ? prev.filter((x) => x !== path) : [...prev, path],
    );
  };

  const handleProfileChange = (nextId: string) => {
    setActiveProfileId(nextId);
    setEditing(false);
    setNotice(null);
    void loadDir(nextId, '/');
  };

  const handleNewProfile = () => {
    setForm(EMPTY_PROFILE);
    setEditing(true);
    setError(null);
    setNotice(null);
  };

  const handleEditActive = () => {
    if (!activeProfile) return;
    setForm({ ...activeProfile });
    setEditing(true);
    setError(null);
    setNotice(null);
  };

  const handleDeleteActive = async () => {
    if (!activeProfile) return;
    setError(null);
    setNotice(null);
    try {
      await fluxClient.webdavDeleteProfile(activeProfile.id);
      const nextList = profiles.filter((p) => p.id !== activeProfile.id);
      setProfiles(nextList);
      if (nextList.length > 0) {
        const nextId = nextList[0].id;
        setActiveProfileId(nextId);
        setEditing(false);
        await loadDir(nextId, '/', true);
      } else {
        setActiveProfileId('');
        browser.setItems([]);
        setForm(EMPTY_PROFILE);
        setEditing(true);
      }
      setNotice(`已刪除伺服器「${activeProfile.name}」`);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  const handleTest = async () => {
    setTesting(true);
    setError(null);
    setNotice(null);
    try {
      const msg = await fluxClient.webdavTest(form);
      setNotice(msg);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setTesting(false);
    }
  };

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    setError(null);
    setNotice(null);
    try {
      const saved = await fluxClient.webdavSaveProfile(form);
      const updatedList = await fluxClient.webdavListProfiles();
      setProfiles(updatedList);
      setActiveProfileId(saved.id);
      setEditing(false);
      setNotice(`已儲存 WebDAV 伺服器「${saved.name}」`);
      await loadDir(saved.id, '/', true);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleDownloadSingle = async (item: RemoteBrowseItem) => {
    if (!activeProfileId || item.isFolder) return;
    setError(null);
    try {
      await fluxClient.webdavDownloadFile(activeProfileId, item.path, item.name);
      const msg = `已加入多線程高速下載：${item.name}`;
      setNotice(msg);
      showToast(msg, 'success');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleDownloadSelected = async () => {
    if (!activeProfileId || selectedPaths.length === 0) return;
    setDownloading(true);
    setError(null);
    setNotice(null);
    try {
      let count = 0;
      for (const path of selectedPaths) {
        const entry = browser.items.find((e) => e.path === path);
        await fluxClient.webdavDownloadFile(activeProfileId, path, entry?.name);
        count++;
      }
      const msg = `已將 ${count} 個 WebDAV 檔案加入多線程高速下載佇列！`;
      setNotice(msg);
      showToast(msg, 'success');
      setSelectedPaths([]);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setDownloading(false);
    }
  };

  const handleUploadCompleted = async () => {
    if (!activeProfileId || !effectiveUploadTaskId) return;
    setUploading(true);
    setError(null);
    setNotice(null);
    try {
      const targetUrl = await fluxClient.webdavUploadTask(
        activeProfileId,
        effectiveUploadTaskId,
        currentPath,
      );
      const msg = `上傳完成：${targetUrl}`;
      setNotice(msg);
      showToast('已成功將完成檔案上傳至 WebDAV 伺服器！', 'success');
      await loadDir(activeProfileId, currentPath, true);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setUploading(false);
    }
  };

  const activeError = error || browser.error;

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(860px, 96vw)' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <HardDrive size={18} style={{ color: '#30d158' }} />
            <h2>WebDAV 雲端與 NAS 直連中樞（Synology / QNAP / OpenList）</h2>
          </div>
          <button type="button" className="btn btn-icon btn-ghost" onClick={onClose}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body" style={{ display: 'grid', gap: '12px' }}>
          {!isTauriRuntime() && (
            <div className="alert-banner warning">
              WebDAV NAS / OpenList 瀏覽與上傳下載僅支援於 FluxGet 桌面版 (.exe) 執行。
            </div>
          )}

          {activeError && <div className="alert-banner danger">{activeError}</div>}
          {notice && <div className="alert-banner info">{notice}</div>}

          {activeProfileId.startsWith('rclone-gdrive-') && (
            <div
              className="alert-banner warning"
              style={{ justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: '8px' }}
            >
              <span style={{ fontSize: '12px' }}>
                <ShieldCheck size={13} style={{ verticalAlign: 'middle', marginRight: '4px' }} />
                <strong>Google Drive 橋接安全提醒：</strong>已啟用 <code>--vfs-fast-fingerprint</code> 與大頁塊加速；下載/上傳建議設 <strong>4～8 線程</strong>防 403/429（日傳上限 750GB），「與我共用」首次列舉最長等待 120 秒。
              </span>
              <button
                type="button"
                className="btn"
                style={{ height: '25px', fontSize: '11.5px', flexShrink: 0 }}
                onClick={() => setCloudSafetyOpen(true)}
              >
                查看安全規則
              </button>
            </div>
          )}

          {/* Top Server Bar */}
          <div
            className="panel-box"
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: '8px',
              flexWrap: 'wrap',
            }}
          >
            <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flex: 1, minWidth: '240px' }}>
              <Server size={15} style={{ color: 'var(--accent-primary)', flexShrink: 0 }} />
              {profiles.length > 0 ? (
                <select
                  aria-label="選擇 WebDAV 伺服器"
                  className="select-control"
                  style={{ flex: 1, minWidth: '280px' }}
                  value={activeProfileId}
                  onChange={(e) => handleProfileChange(e.target.value)}
                >
                  {profiles.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name} ({p.baseUrl})
                    </option>
                  ))}
                </select>
              ) : (
                <span style={{ fontSize: '12.5px', color: 'var(--text-secondary)' }}>
                  尚未設定 WebDAV 伺服器，請填寫下方連線資訊
                </span>
              )}
            </div>

            <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexWrap: 'wrap' }}>
              <button
                type="button"
                className="btn"
                style={{ height: '30px', fontSize: '12px' }}
                onClick={handleNewProfile}
              >
                <Plus size={13} /> 新增伺服器
              </button>
              {activeProfile && !editing && (
                <>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '30px', fontSize: '12px' }}
                    onClick={handleEditActive}
                  >
                    <Edit2 size={13} /> 編輯
                  </button>
                  <button
                    type="button"
                    className="btn btn-danger-soft"
                    style={{ height: '30px', fontSize: '12px' }}
                    onClick={() => void handleDeleteActive()}
                  >
                    <Trash2 size={13} /> 刪除
                  </button>
                </>
              )}
            </div>
          </div>

          {/* Add / Edit Server Form */}
          {editing ? (
            <form
              onSubmit={(e) => void handleSave(e)}
              className="panel-box"
              style={{ display: 'grid', gap: '10px' }}
            >
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: '8px' }}>
                <span style={{ fontSize: '13px', fontWeight: 600 }}>
                  {form.id ? '編輯 WebDAV 伺服器設定' : '新增 WebDAV 伺服器'}
                </span>
                <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexWrap: 'wrap' }}>
                  <span style={{ fontSize: '11.5px', color: 'var(--text-muted)' }}>快速範本：</span>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '24px', padding: '0 8px', fontSize: '11px' }}
                    onClick={() =>
                      setForm((prev) => ({
                        ...prev,
                        name: prev.name || 'Synology NAS',
                        baseUrl: 'http://192.168.1.100:5005',
                      }))
                    }
                  >
                    Synology (:5005)
                  </button>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '24px', padding: '0 8px', fontSize: '11px' }}
                    onClick={() =>
                      setForm((prev) => ({
                        ...prev,
                        name: prev.name || 'QNAP NAS',
                        baseUrl: 'http://192.168.1.100:8080/webdav',
                      }))
                    }
                  >
                    QNAP (/webdav)
                  </button>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '24px', padding: '0 8px', fontSize: '11px' }}
                    onClick={() =>
                      setForm((prev) => ({
                        ...prev,
                        name: prev.name || 'OpenList',
                        baseUrl: 'http://192.168.1.100:5244/dav',
                      }))
                    }
                  >
                    OpenList (/dav)
                  </button>
                </div>
              </div>

              <div className="form-row-2">
                <div className="form-field">
                  <label>伺服器名稱（自訂辨識用）</label>
                  <input
                    type="text"
                    className="input-control"
                    placeholder="例如：家中 Synology NAS / OpenList 影音庫"
                    value={form.name}
                    onChange={(e) => setForm((p) => ({ ...p, name: e.target.value }))}
                  />
                </div>
                <div className="form-field">
                  <label>WebDAV 伺服器網址（含連接埠與掛載路徑）</label>
                  <input
                    type="url"
                    required
                    className="input-control mono"
                    placeholder="https://nas.example.com:5006 或 http://192.168.1.10:5244/dav"
                    value={form.baseUrl}
                    onChange={(e) => setForm((p) => ({ ...p, baseUrl: e.target.value }))}
                  />
                </div>
              </div>

              <div className="form-row-2">
                <div className="form-field">
                  <label>帳號（若為公開唯讀可留空）</label>
                  <input
                    type="text"
                    className="input-control"
                    placeholder="WebDAV 使用者名稱"
                    value={form.username}
                    onChange={(e) => setForm((p) => ({ ...p, username: e.target.value }))}
                  />
                </div>
                <div className="form-field">
                  <label>密碼 / 存取權杖</label>
                  <input
                    type="password"
                    className="input-control"
                    placeholder="密碼"
                    value={form.password}
                    onChange={(e) => setForm((p) => ({ ...p, password: e.target.value }))}
                  />
                </div>
              </div>

              <label
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: '8px',
                  fontSize: '12px',
                  color: 'var(--text-secondary)',
                  cursor: 'pointer',
                }}
              >
                <input
                  type="checkbox"
                  className="task-checkbox"
                  checked={form.allowInsecureTls}
                  onChange={(e) => setForm((p) => ({ ...p, allowInsecureTls: e.target.checked }))}
                />
                <span>
                  允許自簽 HTTPS 憑證（適用於區網 Synology / QNAP NAS 瀏覽、獨立多線程下載與上傳）
                </span>
              </label>

              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: '8px', flexWrap: 'wrap' }}>
                {profiles.length > 0 && (
                  <button
                    type="button"
                    className="btn"
                    onClick={() => setEditing(false)}
                  >
                    取消編輯
                  </button>
                )}
                <button
                  type="button"
                  className="btn"
                  disabled={testing || !form.baseUrl.trim()}
                  onClick={() => void handleTest()}
                >
                  {testing ? <Loader2 size={13} /> : <Wifi size={13} />}
                  {testing ? '連線測試中...' : '測試連線'}
                </button>
                <button
                  type="submit"
                  className="btn btn-primary"
                  disabled={saving || !form.baseUrl.trim()}
                >
                  {saving ? <Loader2 size={13} /> : <Server size={13} />}
                  儲存並瀏覽目錄
                </button>
              </div>
            </form>
          ) : activeProfile ? (
            <>
              {/* Breadcrumbs */}
              <div style={{ display: 'flex', alignItems: 'center', gap: '4px', flexWrap: 'wrap', fontSize: '12.5px' }}>
                {breadcrumbs.map((b, idx) => (
                  <React.Fragment key={b.path}>
                    {idx > 0 && <span style={{ color: 'var(--text-muted)' }}>/</span>}
                    <button
                      type="button"
                      className="btn btn-ghost"
                      style={{ height: '26px', padding: '0 8px', fontSize: '12px' }}
                      onClick={() => void loadDir(activeProfile.id, b.path)}
                    >
                      {b.label}
                    </button>
                  </React.Fragment>
                ))}
              </div>

              {/* Sort & Precision Search Bar */}
              <RemoteSortSearchBar
                allowScopes
                showSizeDateFilters
                query={browser.query}
                onChange={browser.setQueryPatch}
                onRefresh={() => void loadDir(activeProfile.id, currentPath, true)}
                onReset={() => browser.resetFilters(true)}
                loading={browser.loading}
                fromCache={browser.fromCache}
                cachedAtMs={browser.cachedAtMs}
                truncated={browser.truncated}
                totalMatched={browser.totalMatched}
                itemCount={browser.items.length}
              />

              {/* Remote File List */}
              <div
                style={{
                  border: '1px solid var(--border-subtle)',
                  borderRadius: '10px',
                  height: '280px',
                  overflowY: 'auto',
                  background: 'var(--bg-sidebar)',
                }}
              >
                {browser.loading ? (
                  <div style={{ padding: '40px', textAlign: 'center', color: 'var(--text-muted)' }}>
                    <Loader2 size={18} /> 正在讀取 WebDAV 目錄清單...
                  </div>
                ) : browser.items.length === 0 ? (
                  <div style={{ padding: '40px', textAlign: 'center', color: 'var(--text-muted)' }}>
                    沒有符合條件的檔案或資料夾。
                  </div>
                ) : (
                  browser.items.map((item) => {
                    const dateStr = formatEntryDate(item);
                    return (
                      <div
                        key={item.path}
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
                            void browser.navigateTo(item.path);
                            setSelectedPaths([]);
                          }
                        }}
                      >
                        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', minWidth: 0, flex: 1 }}>
                          {item.isFolder ? (
                            <Folder size={16} style={{ color: 'var(--status-warning)', flexShrink: 0 }} />
                          ) : (
                            <input
                              type="checkbox"
                              className="task-checkbox"
                              checked={selectedPaths.includes(item.path)}
                              onChange={() => toggleSelect(item.path)}
                            />
                          )}
                          {!item.isFolder && (
                            <FileIcon size={15} style={{ color: 'var(--accent-text)', flexShrink: 0 }} />
                          )}
                          <div style={{ minWidth: 0, flex: 1 }}>
                            <div
                              style={{
                                overflow: 'hidden',
                                textOverflow: 'ellipsis',
                                whiteSpace: 'nowrap',
                                fontSize: '13px',
                                fontWeight: item.isFolder ? 600 : 400,
                              }}
                              title={item.path}
                            >
                              {item.name}
                            </div>
                            {browser.query.searchScope !== 'currentDir' && item.path !== `/${item.name}` && (
                              <div
                                className="mono"
                                style={{
                                  fontSize: '10.5px',
                                  color: 'var(--text-muted)',
                                  overflow: 'hidden',
                                  textOverflow: 'ellipsis',
                                  whiteSpace: 'nowrap',
                                }}
                              >
                                {item.path}
                              </div>
                            )}
                          </div>
                        </div>

                        <div style={{ display: 'flex', alignItems: 'center', gap: '10px', flexShrink: 0 }}>
                          {!item.isFolder && (
                            <span className="num-tabular" style={{ fontSize: '12px', color: 'var(--text-secondary)' }}>
                              {formatBytes(item.size)}
                            </span>
                          )}
                          {dateStr && (
                            <span
                              className="num-tabular"
                              style={{
                                fontSize: '11px',
                                color: 'var(--text-muted)',
                                maxWidth: '150px',
                                overflow: 'hidden',
                                textOverflow: 'ellipsis',
                                whiteSpace: 'nowrap',
                              }}
                              title={item.modifiedTime ?? dateStr}
                            >
                              {dateStr}
                            </span>
                          )}
                          {item.isFolder ? (
                            <button
                              type="button"
                              className="btn"
                              style={{ height: '26px', fontSize: '11.5px' }}
                              onClick={() => {
                                void browser.navigateTo(item.path);
                                setSelectedPaths([]);
                              }}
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
                              <Download size={12} /> 下載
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

              {/* Upload Completed Local File Bar */}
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
                  <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flex: 1, minWidth: '240px' }}>
                    <Upload size={14} style={{ color: '#30d158', flexShrink: 0 }} />
                    <span style={{ fontSize: '12px', fontWeight: 600, whiteSpace: 'nowrap' }}>
                      上傳已完成任務至目前目錄 ({currentPath})：
                    </span>
                    {completedTasks.length > 0 ? (
                      <select
                        aria-label="選擇要上傳至 WebDAV 的已完成任務"
                        className="select-control"
                        style={{ flex: 1, minWidth: '180px', height: '30px', padding: '0 8px' }}
                        value={effectiveUploadTaskId}
                        onChange={(e) => setUploadTaskId(e.target.value)}
                      >
                        {completedTasks.map((t) => (
                          <option key={t.id} value={t.id}>
                            {t.filename} ({formatBytes(t.totalBytes || t.downloadedBytes)})
                          </option>
                        ))}
                      </select>
                    ) : (
                      <span style={{ fontSize: '12px', color: 'var(--text-muted)' }}>
                        尚無已完成的下載任務可上傳
                      </span>
                    )}
                  </div>

                  <button
                    type="button"
                    className="btn"
                    style={{ height: '30px', fontSize: '12px' }}
                    disabled={!effectiveUploadTaskId || uploading}
                    onClick={() => void handleUploadCompleted()}
                  >
                    {uploading ? <Loader2 size={13} /> : <Upload size={13} />}
                    {uploading ? '串流上傳中...' : '上傳至此資料夾'}
                  </button>
                </div>

                {uploading && (
                  <div style={{ display: 'grid', gap: '4px' }}>
                    <div
                      className="num-tabular"
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        fontSize: '11.5px',
                        color: 'var(--text-secondary)',
                      }}
                    >
                      <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                        正在上傳：{uploadProgress?.filename || '準備中...'}
                      </span>
                      <span>
                        {uploadProgress && uploadProgress.totalBytes > 0
                          ? `${formatBytes(uploadProgress.uploadedBytes)} / ${formatBytes(uploadProgress.totalBytes)} (${uploadProgress.percent.toFixed(1)}%) · ↑ ${formatSpeed(uploadProgress.speedBps)}`
                          : '連線串流中...'}
                      </span>
                    </div>
                    <div className="progress-track" style={{ height: '6px' }}>
                      <div
                        className="progress-fill completed"
                        style={{
                          width: `${Math.max(4, Math.min(100, uploadProgress?.percent ?? 8))}%`,
                        }}
                      />
                    </div>
                  </div>
                )}

                <LocalUploadPanel
                  open={open && Boolean(activeProfileId) && !editing}
                  targetLabel={`WebDAV (${currentPath})`}
                  uploading={uploading}
                  defaultConcurrency={6}
                  onUploadPaths={handleUploadLocalPaths}
                />
              </div>
            </>
          ) : null}
        </div>

        <div className="modal-footer" style={{ justifyContent: 'space-between' }}>
          {activeProfile && !editing ? (
            <button
              type="button"
              className="btn"
              onClick={handleToggleAll}
              disabled={selectableFiles.length === 0}
            >
              <CheckSquare size={13} /> {allSelected ? '取消全選' : `全選檔案 (${selectableFiles.length})`}
            </button>
          ) : (
            <span style={{ fontSize: '12px', color: 'var(--text-muted)' }}>
              支援 HTTP / HTTPS 基本認證，下載任務自動套用多線程加速與斷點續傳
            </span>
          )}

          <div style={{ display: 'flex', gap: '8px' }}>
            <button type="button" className="btn" onClick={onClose}>
              關閉
            </button>
            {activeProfile && !editing && (
              <button
                type="button"
                className="btn btn-primary"
                disabled={selectedPaths.length === 0 || downloading}
                onClick={() => void handleDownloadSelected()}
              >
                {downloading ? <Loader2 size={14} /> : <Download size={14} />}
                多線程高速下載所選 ({selectedPaths.length})
              </button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
