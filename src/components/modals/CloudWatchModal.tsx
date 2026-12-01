import React, { useEffect, useState } from 'react';
import {
  CheckCircle2,
  Cloud,
  FolderOpen,
  FolderSync,
  HardDrive,
  Loader2,
  Plus,
  RefreshCw,
  Trash2,
  X,
} from 'lucide-react';
import { fluxClient, isTauriRuntime } from '../../ipc/client';
import type {
  CloudWatchRule,
  CloudWatchSyncReport,
  GdriveAccountSummary,
  WebDavProfile,
} from '../../ipc/types';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { formatTimestamp } from '../../utils/format';

function createEmptyRule(defaultSaveDir: string): CloudWatchRule {
  const now = Date.now();
  return {
    id:
      typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
        ? crypto.randomUUID()
        : `cw-${now}-${Math.random().toString(36).slice(2, 7)}`,
    name: '',
    enabled: true,
    targetKind: 'gdrive',
    profileId: '',
    folderIdOrPath: '',
    saveDir: defaultSaveDir,
    includeGlobs: '*',
    excludeGlobs: '*.tmp, *.part',
    pollIntervalSecs: 120,
    maxConnections: 16,
    recursive: false,
    lastSyncMs: null,
    lastStatus: 'idle',
    lastError: null,
    createdAtMs: now,
    updatedAtMs: now,
  };
}

export const CloudWatchModal: React.FC = () => {
  const open = useDownloadStore((s) => s.cloudWatchModalOpen);
  const setOpen = useDownloadStore((s) => s.setCloudWatchModalOpen);
  const rules = useDownloadStore((s) => s.cloudWatchRules);
  const refreshRules = useDownloadStore((s) => s.refreshCloudWatchRules);
  const saveRule = useDownloadStore((s) => s.saveCloudWatchRule);
  const deleteRule = useDownloadStore((s) => s.deleteCloudWatchRule);
  const settings = useDownloadStore((s) => s.settings);
  const showToast = useDownloadStore((s) => s.showToast);

  const inTauri = isTauriRuntime();
  const [editing, setEditing] = useState<CloudWatchRule>(() =>
    createEmptyRule(settings?.defaultSaveDir ?? ''),
  );
  const [gdriveAccounts, setGdriveAccounts] = useState<GdriveAccountSummary[]>([]);
  const [webdavProfiles, setWebdavProfiles] = useState<WebDavProfile[]>([]);
  const [saving, setSaving] = useState(false);
  const [syncingId, setSyncingId] = useState<string | null>(null);
  const [reports, setReports] = useState<CloudWatchSyncReport[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setError(null);
    setReports(null);
    setEditing(createEmptyRule(settings?.defaultSaveDir ?? ''));
    void refreshRules().catch(() => {});
    if (inTauri) {
      void fluxClient
        .gdriveListAccounts()
        .then(setGdriveAccounts)
        .catch(() => {});
      void fluxClient
        .webdavListProfiles()
        .then(setWebdavProfiles)
        .catch(() => {});
    }
  }, [open, inTauri, refreshRules, settings?.defaultSaveDir]);

  if (!open) return null;

  const handleSave = async () => {
    if (!editing.name.trim() || !editing.folderIdOrPath.trim()) {
      setError('請輸入規則名稱與雲端資料夾 ID / 路徑');
      return;
    }
    setSaving(true);
    setError(null);
    try {
      await saveRule({
        ...editing,
        name: editing.name.trim(),
        folderIdOrPath: editing.folderIdOrPath.trim(),
        profileId: editing.profileId.trim(),
        saveDir: editing.saveDir.trim() || settings?.defaultSaveDir || '',
        pollIntervalSecs: Math.max(30, editing.pollIntervalSecs || 60),
        updatedAtMs: Date.now(),
      });
      showToast(`已儲存雲端監看規則：${editing.name.trim()}`, 'success');
      setEditing(createEmptyRule(settings?.defaultSaveDir ?? ''));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleToggleEnabled = async (rule: CloudWatchRule) => {
    setError(null);
    try {
      await saveRule({ ...rule, enabled: !rule.enabled, updatedAtMs: Date.now() });
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleSyncNow = async (ruleId?: string) => {
    setSyncingId(ruleId ?? '__all__');
    setError(null);
    setReports(null);
    try {
      const res = await fluxClient.cloudWatchSyncNow(ruleId);
      setReports(res);
      await refreshRules().catch(() => {});
      const totalNew = res.reduce((sum, r) => sum + r.enqueuedCount, 0);
      showToast(
        totalNew > 0
          ? `雲端監看同步完成，已自動加入 ${totalNew} 個新下載任務`
          : '雲端監看同步完成，目前無新增檔案',
        'success',
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSyncingId(null);
    }
  };

  const handlePickSaveDir = async () => {
    try {
      const picked = await fluxClient.pickFolder(editing.saveDir || settings?.defaultSaveDir);
      if (picked) setEditing((prev) => ({ ...prev, saveDir: picked }));
    } catch {
      // ignore
    }
  };

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label="雲端自動監看資料夾"
      onClick={(e) => {
        if (e.target === e.currentTarget) setOpen(false);
      }}
    >
      <div className="modal-card" style={{ maxWidth: '860px' }}>
        <div className="modal-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <FolderSync size={17} style={{ color: 'var(--accent)' }} />
            <span>雲端自動監看資料夾 (Cloud Watch Folder · #05)</span>
            <span className="badge badge-accent">{rules.length} 條規則</span>
          </div>
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <button
              type="button"
              className="btn btn-primary"
              style={{ height: '28px', fontSize: '11.5px' }}
              disabled={syncingId !== null || rules.length === 0}
              onClick={() => void handleSyncNow(undefined)}
            >
              {syncingId === '__all__' ? (
                <Loader2 size={13} className="spin" />
              ) : (
                <RefreshCw size={13} />
              )}
              全部立即同步
            </button>
            <button type="button" className="btn-icon" onClick={() => setOpen(false)} aria-label="關閉">
              <X size={16} />
            </button>
          </div>
        </div>

        <div className="modal-body" style={{ fontSize: '12px' }}>
          <div className="alert-banner" style={{ fontSize: '11.5px' }}>
            <div>
              <strong>自動化雲端追更：</strong>定期輪詢 Google Drive 或 WebDAV 指定目錄，比對{' '}
              <span className="mono">modifiedTime / ETag</span> 並依副檔名 Glob 過濾，發現新檔自動加入高速下載佇列且不重複下載。
            </div>
          </div>

          {error && (
            <div className="alert-banner" style={{ borderColor: 'var(--danger)', color: 'var(--danger)' }}>
              {error}
            </div>
          )}

          {reports && reports.length > 0 && (
            <div className="panel-box" style={{ display: 'grid', gap: '6px' }}>
              <div className="panel-box-header">
                <span style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
                  <CheckCircle2 size={14} style={{ color: 'var(--success)' }} /> 本次同步報告
                </span>
              </div>
              {reports.map((rep) => (
                <div
                  key={rep.ruleId}
                  style={{
                    display: 'flex',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    gap: '8px',
                    flexWrap: 'wrap',
                    padding: '6px 8px',
                    borderRadius: '6px',
                    background: 'var(--bg-elevated)',
                  }}
                >
                  <strong>{rep.ruleName}</strong>
                  <span className="num-tabular" style={{ color: 'var(--text-secondary)' }}>
                    掃描 {rep.scannedCount} · 符合 {rep.matchedCount} · 新入列{' '}
                    <strong style={{ color: 'var(--accent-text)' }}>{rep.enqueuedCount}</strong> · 略過已下載{' '}
                    {rep.skippedCount}
                    {rep.errors.length > 0 ? ` · 錯誤：${rep.errors.join('; ')}` : ''}
                  </span>
                </div>
              ))}
            </div>
          )}

          {/* Existing rules */}
          {rules.length > 0 && (
            <div style={{ display: 'grid', gap: '6px' }}>
              {rules.map((r) => (
                <div
                  key={r.id}
                  style={{
                    display: 'flex',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    gap: '10px',
                    padding: '8px 10px',
                    borderRadius: '8px',
                    background: 'var(--bg-elevated)',
                    border: '1px solid var(--border-subtle)',
                  }}
                >
                  <div style={{ display: 'flex', alignItems: 'flex-start', gap: '8px', minWidth: 0, flex: 1 }}>
                    <input
                      type="checkbox"
                      style={{ marginTop: '3px' }}
                      checked={r.enabled}
                      onChange={() => void handleToggleEnabled(r)}
                    />
                    <div style={{ minWidth: 0, flex: 1 }}>
                      <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexWrap: 'wrap' }}>
                        {r.targetKind === 'gdrive' ? (
                          <Cloud size={13} style={{ color: 'var(--accent-text)' }} />
                        ) : (
                          <HardDrive size={13} style={{ color: '#30d158' }} />
                        )}
                        <strong>{r.name}</strong>
                        <span className="badge">{r.targetKind === 'gdrive' ? 'Google Drive' : 'WebDAV'}</span>
                        <span className="badge">每 {r.pollIntervalSecs}s</span>
                        {r.recursive && <span className="badge">含子目錄</span>}
                        <span
                          className={`badge ${
                            r.lastStatus === 'ok'
                              ? 'badge-success'
                              : r.lastStatus === 'error'
                                ? 'badge-danger'
                                : ''
                          }`}
                        >
                          {r.lastStatus === 'ok'
                            ? '同步正常'
                            : r.lastStatus === 'error'
                              ? '同步異常'
                              : '待同步'}
                        </span>
                      </div>
                      <div className="mono" style={{ fontSize: '11px', color: 'var(--text-tertiary)', marginTop: '2px' }}>
                        遠端：{r.folderIdOrPath} → 本機：{r.saveDir || '(預設下載資料夾)'} · 過濾：{r.includeGlobs || '*'}
                        {r.lastSyncMs ? ` · 上次：${formatTimestamp(r.lastSyncMs)}` : ''}
                      </div>
                      {r.lastError && (
                        <div style={{ fontSize: '11px', color: 'var(--danger)', marginTop: '2px' }}>
                          {r.lastError}
                        </div>
                      )}
                    </div>
                  </div>
                  <div style={{ display: 'flex', gap: '5px', flexShrink: 0 }}>
                    <button
                      type="button"
                      className="btn"
                      style={{ height: '26px', padding: '0 8px', fontSize: '11px' }}
                      disabled={syncingId !== null}
                      onClick={() => void handleSyncNow(r.id)}
                    >
                      {syncingId === r.id ? (
                        <Loader2 size={12} className="spin" />
                      ) : (
                        <RefreshCw size={12} />
                      )}
                      立即同步
                    </button>
                    <button
                      type="button"
                      className="btn"
                      style={{ height: '26px', padding: '0 8px', fontSize: '11px' }}
                      onClick={() => {
                        setEditing(r);
                        setError(null);
                      }}
                    >
                      編輯
                    </button>
                    <button
                      type="button"
                      className="btn-icon btn-danger-soft"
                      title="刪除規則"
                      onClick={() => void deleteRule(r.id)}
                    >
                      <Trash2 size={13} />
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}

          {/* Create / Edit Rule Form */}
          <div className="panel-box" style={{ display: 'grid', gap: '8px' }}>
            <div className="panel-box-header">
              <span>新增或編輯監看規則</span>
              <button
                type="button"
                className="btn btn-ghost"
                style={{ height: '22px', fontSize: '11px', padding: '0 8px' }}
                onClick={() => setEditing(createEmptyRule(settings?.defaultSaveDir ?? ''))}
              >
                <Plus size={12} /> 重設表單
              </button>
            </div>

            <div className="form-row-2">
              <div className="form-field">
                <label>規則名稱</label>
                <input
                  type="text"
                  className="input-control"
                  placeholder="例如：自動拉取 GDrive 模型更新"
                  value={editing.name}
                  onChange={(e) => setEditing({ ...editing, name: e.target.value })}
                />
              </div>
              <div className="form-field">
                <label>雲端來源類型</label>
                <select
                  className="select-control"
                  value={editing.targetKind}
                  onChange={(e) =>
                    setEditing({
                      ...editing,
                      targetKind: e.target.value as 'gdrive' | 'webdav',
                      profileId: '',
                    })
                  }
                >
                  <option value="gdrive">Google Drive</option>
                  <option value="webdav">WebDAV / OpenList NAS</option>
                </select>
              </div>
            </div>

            <div className="form-row-2">
              <div className="form-field">
                <label>
                  {editing.targetKind === 'gdrive' ? 'Google 帳號 (留空使用目前啟用帳號)' : 'WebDAV 設定檔'}
                </label>
                {editing.targetKind === 'gdrive' ? (
                  gdriveAccounts.length > 0 ? (
                    <select
                      className="select-control"
                      value={editing.profileId}
                      onChange={(e) => setEditing({ ...editing, profileId: e.target.value })}
                    >
                      <option value="">(使用目前作用中 Google 帳號)</option>
                      {gdriveAccounts.map((acc) => (
                        <option key={acc.id} value={acc.id}>
                          {acc.email || acc.displayName || acc.id}
                        </option>
                      ))}
                    </select>
                  ) : (
                    <input
                      type="text"
                      className="input-control mono"
                      placeholder="留空 (使用預設帳號)"
                      value={editing.profileId}
                      onChange={(e) => setEditing({ ...editing, profileId: e.target.value })}
                    />
                  )
                ) : webdavProfiles.length > 0 ? (
                  <select
                    className="select-control"
                    value={editing.profileId}
                    onChange={(e) => setEditing({ ...editing, profileId: e.target.value })}
                  >
                    <option value="">選擇 WebDAV 設定檔...</option>
                    {webdavProfiles.map((p) => (
                      <option key={p.id} value={p.id}>
                        {p.name} ({p.baseUrl})
                      </option>
                    ))}
                  </select>
                ) : (
                  <input
                    type="text"
                    className="input-control mono"
                    placeholder="WebDAV Profile ID"
                    value={editing.profileId}
                    onChange={(e) => setEditing({ ...editing, profileId: e.target.value })}
                  />
                )}
              </div>

              <div className="form-field">
                <label>
                  {editing.targetKind === 'gdrive' ? 'Google Drive Folder ID (或 root)' : 'WebDAV 遠端目錄路徑'}
                </label>
                <input
                  type="text"
                  className="input-control mono"
                  placeholder={editing.targetKind === 'gdrive' ? '例如：root 或 1A2b3C...' : '例如：/Downloads/Models'}
                  value={editing.folderIdOrPath}
                  onChange={(e) => setEditing({ ...editing, folderIdOrPath: e.target.value })}
                />
              </div>
            </div>

            <div className="form-row-2">
              <div className="form-field">
                <label>本機下載儲存資料夾</label>
                <div style={{ display: 'flex', gap: '6px' }}>
                  <input
                    type="text"
                    className="input-control mono"
                    placeholder="預設下載資料夾"
                    value={editing.saveDir}
                    onChange={(e) => setEditing({ ...editing, saveDir: e.target.value })}
                  />
                  {inTauri && (
                    <button type="button" className="btn" onClick={() => void handlePickSaveDir()}>
                      <FolderOpen size={14} /> 瀏覽
                    </button>
                  )}
                </div>
              </div>
              <div className="form-field">
                <label>輪詢檢查間隔 (秒，最小 30s)</label>
                <input
                  type="number"
                  min={30}
                  step={10}
                  className="input-control num-tabular"
                  value={editing.pollIntervalSecs}
                  onChange={(e) =>
                    setEditing({
                      ...editing,
                      pollIntervalSecs: Math.max(30, Number(e.target.value) || 30),
                    })
                  }
                />
              </div>
            </div>

            <div className="form-row-2">
              <div className="form-field">
                <label>包含檔名 Glob (逗號分隔，如 *.gguf, *.zip)</label>
                <input
                  type="text"
                  className="input-control mono"
                  placeholder="* 或 *.gguf, *.safetensors"
                  value={editing.includeGlobs}
                  onChange={(e) => setEditing({ ...editing, includeGlobs: e.target.value })}
                />
              </div>
              <div className="form-field">
                <label>排除檔名 Glob (逗號分隔，如 *.tmp, *.part)</label>
                <input
                  type="text"
                  className="input-control mono"
                  placeholder="*.tmp, *.part"
                  value={editing.excludeGlobs}
                  onChange={(e) => setEditing({ ...editing, excludeGlobs: e.target.value })}
                />
              </div>
            </div>

            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: '10px' }}>
              <div style={{ display: 'flex', gap: '16px' }}>
                <label style={{ display: 'flex', alignItems: 'center', gap: '6px', cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={editing.recursive}
                    onChange={(e) => setEditing({ ...editing, recursive: e.target.checked })}
                  />
                  遞迴掃描子資料夾
                </label>
                <label style={{ display: 'flex', alignItems: 'center', gap: '6px', cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={editing.enabled}
                    onChange={(e) => setEditing({ ...editing, enabled: e.target.checked })}
                  />
                  儲存後立即啟用定時輪詢
                </label>
              </div>
              <button
                type="button"
                className="btn btn-primary"
                disabled={saving}
                onClick={() => void handleSave()}
              >
                {saving ? <Loader2 size={13} className="spin" /> : <Plus size={13} />}
                儲存監看規則
              </button>
            </div>
          </div>
        </div>

        <div className="modal-footer">
          <button type="button" className="btn" onClick={() => setOpen(false)}>
            關閉
          </button>
        </div>
      </div>
    </div>
  );
};
