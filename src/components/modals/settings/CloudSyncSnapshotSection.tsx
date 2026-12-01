import React, { useEffect, useState } from 'react';
import {
  Cloud,
  Download,
  Eye,
  EyeOff,
  KeyRound,
  Loader2,
  ShieldCheck,
  Upload,
} from 'lucide-react';
import { fluxClient } from '../../../ipc/client';
import type {
  CloudSyncResult,
  CloudSyncTargetConfig,
  GdriveAccountSummary,
  WebDavProfile,
} from '../../../ipc/types';
import { useDownloadStore } from '../../../stores/useDownloadStore';
import { formatTimestamp } from '../../../utils/format';

interface CloudSyncSnapshotSectionProps {
  webdavProfiles: WebDavProfile[];
  inTauri: boolean;
}

export const CloudSyncSnapshotSection: React.FC<CloudSyncSnapshotSectionProps> = ({
  webdavProfiles,
  inTauri,
}) => {
  const showToast = useDownloadStore((s) => s.showToast);
  const reloadAfterSync = useDownloadStore((s) => s.reloadAfterSync);

  const [cfg, setCfg] = useState<CloudSyncTargetConfig>({
    enabled: false,
    targetKind: 'gdrive_appdata',
    profileId: '',
    remotePath: '/.fluxget-sync/fluxget-sync-v1.enc.json',
    autoSync: false,
    lastSyncMs: null,
    lastRevision: 0,
    lastDirection: '',
    lastError: null,
  });
  const [gdriveAccounts, setGdriveAccounts] = useState<GdriveAccountSummary[]>([]);
  const [passphrase, setPassphrase] = useState('');
  const [showPass, setShowPass] = useState(false);
  const [busy, setBusy] = useState<'save' | 'push' | 'pull' | null>(null);
  const [result, setResult] = useState<CloudSyncResult | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    void fluxClient
      .cloudSyncGetConfig()
      .then(setCfg)
      .catch(() => {});
    if (inTauri) {
      void fluxClient
        .gdriveListAccounts()
        .then(setGdriveAccounts)
        .catch(() => {});
    }
  }, [inTauri]);

  const handleSave = async () => {
    setBusy('save');
    setError(null);
    try {
      const saved = await fluxClient.cloudSyncSaveConfig(cfg);
      setCfg(saved);
      showToast('已儲存跨機加密同步目標設定', 'success');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(null);
    }
  };

  const handlePush = async () => {
    if (!passphrase.trim()) {
      setError('請輸入端對端加解密密碼 (Passphrase)');
      return;
    }
    setBusy('push');
    setError(null);
    setResult(null);
    try {
      const res = await fluxClient.cloudSyncPush(passphrase, cfg);
      setResult(res);
      const latest = await fluxClient.cloudSyncGetConfig().catch(() => null);
      if (latest) setCfg(latest);
      showToast('跨機加密快照推送成功', 'success');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(null);
    }
  };

  const handlePull = async () => {
    if (!passphrase.trim()) {
      setError('請輸入解密密碼 (Passphrase)');
      return;
    }
    setBusy('pull');
    setError(null);
    setResult(null);
    try {
      const res = await fluxClient.cloudSyncPull(passphrase, cfg);
      setResult(res);
      const latest = await fluxClient.cloudSyncGetConfig().catch(() => null);
      if (latest) setCfg(latest);
      await reloadAfterSync().catch(() => {});
      showToast('已從雲端拉取並還原跨機設定與佇列', 'success');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '10px' }}>
      <div className="panel-box-header" style={{ flexWrap: 'wrap', gap: '8px' }}>
        <span style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
          <Cloud size={14} /> 跨機加密設定與佇列同步 (#19 · AES-256-GCM + PBKDF2)
        </span>
        <span className="badge badge-accent">
          {cfg.lastRevision > 0 ? `版本 Rev.${cfg.lastRevision}` : '尚未同步'}
        </span>
      </div>

      <div className="alert-banner" style={{ fontSize: '11.5px', display: 'flex', gap: '8px', alignItems: 'flex-start' }}>
        <ShieldCheck size={15} style={{ flexShrink: 0, color: 'var(--accent)' }} />
        <div>
          使用 <span className="mono">PBKDF2-HMAC-SHA256 (100k) + AES-256-GCM</span> 端對端加密路由規則、Proxy 分流、雲端監看規則與待下載佇列（自動剝離本機絕對路徑與明文憑證，且加密密碼絕不儲存於本機磁碟）。
        </div>
      </div>

      <div className="form-row-2">
        <div className="form-field">
          <label>雲端同步存放位置</label>
          <select
            className="select-control"
            value={cfg.targetKind}
            onChange={(e) => setCfg({ ...cfg, targetKind: e.target.value, profileId: '' })}
          >
            <option value="gdrive_appdata">Google Drive 專屬隱藏空間 (appDataFolder)</option>
            <option value="webdav">WebDAV / OpenList NAS 自訂路徑</option>
          </select>
        </div>

        <div className="form-field">
          <label>{cfg.targetKind === 'gdrive_appdata' ? 'Google 帳號' : 'WebDAV 設定檔'}</label>
          {cfg.targetKind === 'gdrive_appdata' ? (
            gdriveAccounts.length > 0 ? (
              <select
                className="select-control"
                value={cfg.profileId}
                onChange={(e) => setCfg({ ...cfg, profileId: e.target.value })}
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
                value={cfg.profileId}
                onChange={(e) => setCfg({ ...cfg, profileId: e.target.value })}
              />
            )
          ) : webdavProfiles.length > 0 ? (
            <select
              className="select-control"
              value={cfg.profileId}
              onChange={(e) => setCfg({ ...cfg, profileId: e.target.value })}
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
              value={cfg.profileId}
              onChange={(e) => setCfg({ ...cfg, profileId: e.target.value })}
            />
          )}
        </div>
      </div>

      {cfg.targetKind === 'webdav' && (
        <div className="form-field">
          <label>WebDAV 加密快照檔案路徑</label>
          <input
            type="text"
            className="input-control mono"
            placeholder="/.fluxget-sync/fluxget-sync-v1.enc.json"
            value={cfg.remotePath}
            onChange={(e) => setCfg({ ...cfg, remotePath: e.target.value })}
          />
        </div>
      )}

      <div className="form-field">
        <label style={{ display: 'flex', alignItems: 'center', gap: '5px' }}>
          <KeyRound size={12} /> 端對端加解密密碼 (Passphrase，僅存於本次輸入記憶體)
        </label>
        <div style={{ display: 'flex', gap: '6px' }}>
          <input
            type={showPass ? 'text' : 'password'}
            className="input-control"
            placeholder="請輸入跨裝置共用的同步密碼..."
            value={passphrase}
            onChange={(e) => setPassphrase(e.target.value)}
          />
          <button
            type="button"
            className="btn-icon"
            onClick={() => setShowPass((v) => !v)}
            title={showPass ? '隱藏密碼' : '顯示密碼'}
          >
            {showPass ? <EyeOff size={14} /> : <Eye size={14} />}
          </button>
        </div>
      </div>

      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: '8px' }}>
        <div style={{ display: 'flex', gap: '14px', flexWrap: 'wrap' }}>
          <label style={{ display: 'flex', alignItems: 'center', gap: '6px', cursor: 'pointer' }}>
            <input
              type="checkbox"
              checked={cfg.enabled}
              onChange={(e) => setCfg({ ...cfg, enabled: e.target.checked })}
            />
            啟用跨機加密同步
          </label>
          <label style={{ display: 'flex', alignItems: 'center', gap: '6px', cursor: 'pointer' }}>
            <input
              type="checkbox"
              checked={cfg.autoSync}
              onChange={(e) => setCfg({ ...cfg, autoSync: e.target.checked })}
            />
            自動同步提示/排程
          </label>
        </div>

        <div style={{ display: 'flex', gap: '6px', flexWrap: 'wrap' }}>
          <button type="button" className="btn" disabled={busy !== null} onClick={() => void handleSave()}>
            {busy === 'save' ? <Loader2 size={13} className="spin" /> : null}
            儲存目標設定
          </button>
          <button
            type="button"
            className="btn btn-primary"
            disabled={busy !== null || !passphrase.trim()}
            onClick={() => void handlePush()}
          >
            {busy === 'push' ? <Loader2 size={13} className="spin" /> : <Upload size={13} />}
            加密推送 (Push)
          </button>
          <button
            type="button"
            className="btn"
            disabled={busy !== null || !passphrase.trim()}
            onClick={() => void handlePull()}
          >
            {busy === 'pull' ? <Loader2 size={13} className="spin" /> : <Download size={13} />}
            解密還原 (Pull)
          </button>
        </div>
      </div>

      {(cfg.lastSyncMs || cfg.lastError) && (
        <div style={{ fontSize: '11.5px', color: cfg.lastError ? 'var(--danger)' : 'var(--text-tertiary)' }}>
          {cfg.lastError
            ? `上次錯誤：${cfg.lastError}`
            : `上次同步 (${cfg.lastDirection || 'sync'})：${cfg.lastSyncMs ? formatTimestamp(cfg.lastSyncMs) : ''}`}
        </div>
      )}

      {error && (
        <div className="alert-banner" style={{ borderColor: 'var(--danger)', color: 'var(--danger)' }}>
          {error}
        </div>
      )}

      {result && (
        <div className="alert-banner" style={{ borderColor: 'var(--success)', fontSize: '11.5px' }}>
          <strong>
            {result.direction === 'push' ? '推送完成' : '還原完成'} (Rev.{result.revision})：
          </strong>
          {result.message}
          {result.direction === 'pull' && (
            <span>
              {' '}
              · 匯入分流規則 {result.importedRouteRules} / Proxy {result.importedProxyRules} / 雲端監看{' '}
              {result.importedWatchRules} / 佇列任務 {result.importedQueuedTasks}
            </span>
          )}
        </div>
      )}
    </div>
  );
};
