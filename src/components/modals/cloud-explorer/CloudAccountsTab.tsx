import React, { useCallback, useEffect, useState } from 'react';
import {
  Cloud,
  Download,
  Edit2,
  FolderOpen,
  HardDrive,
  Loader2,
  LogIn,
  LogOut,
  Play,
  Plus,
  Server,
  ShieldCheck,
  Square,
  Trash2,
  Users,
  Wifi,
} from 'lucide-react';
import { fluxClient, isTauriRuntime } from '../../../ipc/client';
import type {
  GdriveStatus,
  RcloneDriveStatus,
  WebDavProfile,
} from '../../../ipc/types';
import { useDownloadStore } from '../../../stores/useDownloadStore';
import { formatBytes } from '../../../utils/format';

export interface CloudAccountsTabProps {
  readonly initialSection?: 'webdav' | 'gdrive';
  readonly onTargetsChanged: (selectHint?: {
    targetKind?: 'gdrive' | 'webdav';
    profileId?: string;
  }) => Promise<void>;
  readonly onJumpBrowse: (
    targetKind: 'gdrive' | 'webdav',
    profileId?: string,
  ) => void;
  readonly onOpenSafety: () => void;
  readonly onNotice: (msg: string) => void;
  readonly onError: (msg: string) => void;
}

const EMPTY_WEBDAV_PROFILE: WebDavProfile = {
  id: '',
  name: '',
  baseUrl: '',
  username: '',
  password: '',
  allowInsecureTls: false,
};

export const CloudAccountsTab: React.FC<CloudAccountsTabProps> = ({
  initialSection = 'webdav',
  onTargetsChanged,
  onJumpBrowse,
  onOpenSafety,
  onNotice,
  onError,
}) => {
  const showToast = useDownloadStore((s) => s.showToast);

  const [section, setSection] = useState<'webdav' | 'gdrive'>(initialSection);

  // WebDAV profile CRUD state
  const [profiles, setProfiles] = useState<WebDavProfile[]>([]);
  const [editing, setEditing] = useState(false);
  const [form, setForm] = useState<WebDavProfile>(EMPTY_WEBDAV_PROFILE);
  const [testing, setTesting] = useState(false);
  const [saving, setSaving] = useState(false);

  // Google Drive Rclone & Custom OAuth state
  const [gdriveMode, setGdriveMode] = useState<'rclone' | 'custom'>('rclone');
  const [rcloneStatus, setRcloneStatus] = useState<RcloneDriveStatus | null>(null);
  const [rcloneBusy, setRcloneBusy] = useState(false);
  const [gdriveStatus, setGdriveStatus] = useState<GdriveStatus | null>(null);
  const [clientId, setClientId] = useState('');
  const [clientSecret, setClientSecret] = useState('');
  const [loggingIn, setLoggingIn] = useState(false);
  const [addingAccount, setAddingAccount] = useState(false);

  useEffect(() => {
    setSection(initialSection);
  }, [initialSection]);

  const loadAll = useCallback(async () => {
    try {
      const [wdList, rc, gd] = await Promise.all([
        fluxClient.webdavListProfiles().catch(() => [] as WebDavProfile[]),
        fluxClient.rcloneStatus().catch(() => null),
        fluxClient.gdriveStatus().catch(() => null),
      ]);
      setProfiles(wdList);
      if (rc) setRcloneStatus(rc);
      if (gd) {
        setGdriveStatus(gd);
        if (gd.clientId) setClientId((prev) => prev || gd.clientId);
        if (gd.signedIn) setGdriveMode('custom');
      }
    } catch (err) {
      onError(err instanceof Error ? err.message : String(err));
    }
  }, [onError]);

  useEffect(() => {
    void loadAll();
  }, [loadAll]);

  const handleTestWebdav = async () => {
    setTesting(true);
    onError('');
    try {
      const msg = await fluxClient.webdavTest(form);
      onNotice(msg);
    } catch (err) {
      onError(err instanceof Error ? err.message : String(err));
    } finally {
      setTesting(false);
    }
  };

  const handleSaveWebdav = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    onError('');
    try {
      const saved = await fluxClient.webdavSaveProfile(form);
      const updated = await fluxClient.webdavListProfiles();
      setProfiles(updated);
      setEditing(false);
      const msg = `已儲存 WebDAV 伺服器「${saved.name}」`;
      onNotice(msg);
      showToast(msg, 'success');
      await onTargetsChanged({ targetKind: 'webdav', profileId: saved.id });
    } catch (err) {
      onError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  const handleDeleteWebdav = async (profile: WebDavProfile) => {
    onError('');
    try {
      await fluxClient.webdavDeleteProfile(profile.id);
      const updated = await fluxClient.webdavListProfiles();
      setProfiles(updated);
      const msg = `已刪除伺服器「${profile.name}」`;
      onNotice(msg);
      await onTargetsChanged();
    } catch (err) {
      onError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleGdriveLogin = async (e: React.FormEvent) => {
    e.preventDefault();
    setLoggingIn(true);
    onError('');
    try {
      const st = await fluxClient.gdriveLogin(clientId, clientSecret || undefined);
      setGdriveStatus(st);
      setAddingAccount(false);
      if (st.signedIn) {
        const msg = `已登入 Google 帳號：${st.email ?? st.displayName ?? ''}`;
        onNotice(msg);
        showToast(msg, 'success');
        await onTargetsChanged({ targetKind: 'gdrive', profileId: st.activeAccountId ?? undefined });
      }
    } catch (err) {
      onError(err instanceof Error ? err.message : String(err));
    } finally {
      setLoggingIn(false);
    }
  };

  const handleSwitchAccount = async (accountId: string) => {
    onError('');
    try {
      const st = await fluxClient.gdriveSwitchAccount(accountId);
      setGdriveStatus(st);
      const msg = `已切換至 Google 帳號：${st.email ?? accountId}`;
      onNotice(msg);
      showToast(msg, 'success');
      await onTargetsChanged({ targetKind: 'gdrive', profileId: st.activeAccountId ?? accountId });
    } catch (err) {
      onError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleRemoveAccount = async (accountId: string) => {
    onError('');
    try {
      const st = await fluxClient.gdriveRemoveAccount(accountId);
      setGdriveStatus(st);
      onNotice('已移除 Google Drive 帳號');
      await onTargetsChanged();
    } catch (err) {
      onError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleLogoutAll = async () => {
    onError('');
    try {
      const st = await fluxClient.gdriveLogout();
      setGdriveStatus(st);
      onNotice('已登出所有自訂 OAuth Google 帳號');
      await onTargetsChanged();
    } catch (err) {
      onError(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: '12px', minHeight: 0, overflowY: 'auto' }}>
      {!isTauriRuntime() && (
        <div className="alert-banner warning">
          WebDAV NAS 與 Google Drive 帳號授權設定僅支援於 FluxGet 桌面版 (.exe) 執行。
        </div>
      )}

      <div
        className="alert-banner warning"
        style={{ justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: '8px' }}
      >
        <span style={{ fontSize: '12px' }}>
          <ShieldCheck size={13} style={{ verticalAlign: 'middle', marginRight: '4px' }} />
          <strong>配額與防封鎖建議：</strong>Google Drive 單日上傳上限 750 GB、建議 <strong>4～8 線程</strong>防 403/429；區網 NAS / OpenList 支援自簽憑證與高併發傳輸。
        </span>
        <button
          type="button"
          className="btn"
          style={{ height: '25px', fontSize: '11.5px', flexShrink: 0 }}
          onClick={onOpenSafety}
        >
          查看完整安全規則
        </button>
      </div>

      {/* Sub-Section Switcher */}
      <div className="segmented-switch" role="tablist" style={{ alignSelf: 'flex-start' }}>
        <button
          type="button"
          className={`segmented-btn ${section === 'webdav' ? 'active' : ''}`}
          onClick={() => setSection('webdav')}
        >
          <HardDrive size={13} /> WebDAV NAS / OpenList ({profiles.length})
        </button>
        <button
          type="button"
          className={`segmented-btn ${section === 'gdrive' ? 'active' : ''}`}
          onClick={() => setSection('gdrive')}
        >
          <Cloud size={13} /> Google Drive 帳號 & Rclone 橋接
        </button>
      </div>

      {section === 'webdav' ? (
        <div style={{ display: 'grid', gap: '12px' }}>
          <div className="panel-box" style={{ display: 'grid', gap: '10px' }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: '7px', fontSize: '13px', fontWeight: 600 }}>
                <Server size={15} style={{ color: 'var(--status-success)' }} />
                <span>已設定的 WebDAV / NAS 伺服器</span>
              </div>
              <button
                type="button"
                className="btn btn-primary"
                style={{ height: '28px', fontSize: '12px' }}
                onClick={() => {
                  setForm(EMPTY_WEBDAV_PROFILE);
                  setEditing(true);
                  onError('');
                }}
              >
                <Plus size={13} /> 新增伺服器
              </button>
            </div>

            {profiles.length === 0 ? (
              <div style={{ fontSize: '12.5px', color: 'var(--text-muted)', padding: '8px 0' }}>
                尚未設定 WebDAV 伺服器，點擊右上方「新增伺服器」或使用下方快速範本建立連線。
              </div>
            ) : (
              <div style={{ display: 'grid', gap: '6px' }}>
                {profiles.map((p) => {
                  const isRcloneManaged = p.id.startsWith('rclone-gdrive-');
                  return (
                    <div
                      key={p.id}
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        gap: '10px',
                        padding: '8px 10px',
                        borderRadius: '9px',
                        background: 'var(--bg-sidebar)',
                        border: '1px solid var(--border-subtle)',
                        flexWrap: 'wrap',
                      }}
                    >
                      <div style={{ minWidth: 0, flex: 1 }}>
                        <div style={{ fontWeight: 600, fontSize: '12.5px', display: 'flex', alignItems: 'center', gap: '6px', flexWrap: 'wrap' }}>
                          <span>{p.name}</span>
                          {isRcloneManaged && (
                            <span className="badge badge-accent" style={{ fontSize: '10px' }}>
                              Rclone 自動橋接
                            </span>
                          )}
                        </div>
                        <div className="mono" style={{ fontSize: '11.5px', color: 'var(--text-muted)', wordBreak: 'break-all' }}>
                          {p.baseUrl}
                        </div>
                      </div>
                      <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexShrink: 0 }}>
                        <button
                          type="button"
                          className="btn"
                          style={{ height: '26px', fontSize: '11.5px', padding: '0 9px' }}
                          onClick={() => onJumpBrowse('webdav', p.id)}
                        >
                          <FolderOpen size={12} /> 瀏覽
                        </button>
                        {!isRcloneManaged && (
                          <>
                            <button
                              type="button"
                              className="btn"
                              style={{ height: '26px', fontSize: '11.5px', padding: '0 9px' }}
                              onClick={() => {
                                setForm({ ...p });
                                setEditing(true);
                                onError('');
                              }}
                            >
                              <Edit2 size={12} /> 編輯
                            </button>
                            <button
                              type="button"
                              className="btn btn-danger-soft"
                              style={{ height: '26px', fontSize: '11.5px', padding: '0 9px' }}
                              onClick={() => void handleDeleteWebdav(p)}
                            >
                              <Trash2 size={12} /> 刪除
                            </button>
                          </>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </div>

          {(editing || profiles.length === 0) && (
            <form
              onSubmit={(e) => void handleSaveWebdav(e)}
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
                {profiles.length > 0 && editing && (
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
                  onClick={() => void handleTestWebdav()}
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
          )}
        </div>
      ) : (
        <div style={{ display: 'grid', gap: '12px' }}>
          <div className="segmented-switch" role="group" aria-label="Google Drive 連線方式" style={{ alignSelf: 'flex-start' }}>
            <button
              type="button"
              className={`segmented-btn ${gdriveMode === 'rclone' ? 'active' : ''}`}
              onClick={() => setGdriveMode('rclone')}
            >
              🚀 Rclone 一鍵免設定登入（推薦）
            </button>
            <button
              type="button"
              className={`segmented-btn ${gdriveMode === 'custom' ? 'active' : ''}`}
              onClick={() => setGdriveMode('custom')}
            >
              🔑 自訂 Google Cloud OAuth 登入
            </button>
          </div>

          {gdriveMode === 'rclone' ? (
            <div style={{ display: 'grid', gap: '10px' }}>
              <div className="panel-box" style={{ fontSize: '12.5px', lineHeight: 1.6 }}>
                <div style={{ fontWeight: 600, marginBottom: '4px', color: 'var(--text-primary)' }}>
                  免申請 API 金鑰，直接用自己的 Google 帳號登入！
                </div>
                <div style={{ color: 'var(--text-secondary)' }}>
                  • 透過開源 <strong>Rclone</strong> 內建 OAuth 登入 Google 帳號，自動開啟「我的雲端硬碟」與「與我共用」雙本地 WebDAV 通道。<br />
                  • 內建 <code>--tpslimit 8</code> 與 <code>--vfs-fast-fingerprint</code> 防限流加速，掛載後可直接在左側「所有已掛載空間」瀏覽、上傳與雲對雲串流。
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
                      onError('');
                      void fluxClient
                        .rcloneInstall()
                        .then((st) => {
                          setRcloneStatus(st);
                          onNotice('Rclone 核心安裝完成！請接著點選「一鍵登入 Google 帳號」。');
                        })
                        .catch((e) => onError(e instanceof Error ? e.message : String(e)))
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
                        onError('');
                        void fluxClient
                          .rcloneAuthorize()
                          .then(async (st) => {
                            setRcloneStatus(st);
                            onNotice('Google 帳號授權成功，已自動啟動本地安全 WebDAV 雙通道！');
                            await onTargetsChanged({
                              targetKind: 'webdav',
                              profileId: st.myDriveProfileId,
                            });
                          })
                          .catch((e) => onError(e instanceof Error ? e.message : String(e)))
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
                            .then(async (st) => {
                              setRcloneStatus(st);
                              onNotice('已登出 Rclone Google 帳號並移除本地橋接設定');
                              await onTargetsChanged();
                            })
                            .catch((e) => onError(e instanceof Error ? e.message : String(e)))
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
                          .then(async (st) => {
                            setRcloneStatus(st);
                            await onTargetsChanged();
                          })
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
                        onError('');
                        void fluxClient
                          .rcloneStart()
                          .then(async (st) => {
                            setRcloneStatus(st);
                            onNotice('WebDAV 雙通道已啟動，可直接切換至「檔案瀏覽」開始操作！');
                            await onTargetsChanged({
                              targetKind: 'webdav',
                              profileId: st.myDriveProfileId,
                            });
                          })
                          .catch((e) => onError(e instanceof Error ? e.message : String(e)))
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
                    onClick={() => onJumpBrowse('webdav', rcloneStatus.myDriveProfileId)}
                  >
                    <HardDrive size={14} /> 瀏覽「我的雲端硬碟」
                  </button>
                  <button
                    type="button"
                    className="btn"
                    style={{ flex: 1, minWidth: '200px' }}
                    onClick={() => onJumpBrowse('webdav', rcloneStatus.sharedProfileId)}
                  >
                    <Users size={14} /> 瀏覽「與我共用的項目」
                  </button>
                </div>
              )}
            </div>
          ) : (
            <div style={{ display: 'grid', gap: '12px' }}>
              {gdriveStatus?.signedIn && (
                <div className="panel-box" style={{ display: 'grid', gap: '8px' }}>
                  <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '10px', flexWrap: 'wrap' }}>
                    <div style={{ fontSize: '12.5px' }}>
                      <div style={{ fontWeight: 600 }}>
                        {gdriveStatus.displayName ?? 'Google 使用者'}{' '}
                        <span style={{ color: 'var(--text-muted)', fontWeight: 400 }}>
                          ({gdriveStatus.email})
                        </span>
                      </div>
                      {gdriveStatus.storageLimit && gdriveStatus.storageUsage !== null && (
                        <div className="num-tabular" style={{ fontSize: '11.5px', color: 'var(--text-secondary)' }}>
                          雲端空間已用：{formatBytes(gdriveStatus.storageUsage)} / {formatBytes(gdriveStatus.storageLimit)}
                        </div>
                      )}
                    </div>
                    <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexWrap: 'wrap' }}>
                      <button
                        type="button"
                        className="btn btn-primary"
                        style={{ height: '28px', fontSize: '11.5px' }}
                        onClick={() =>
                          onJumpBrowse('gdrive', gdriveStatus.activeAccountId ?? undefined)
                        }
                      >
                        <FolderOpen size={12} /> 瀏覽此帳號
                      </button>
                      <button
                        type="button"
                        className="btn"
                        style={{ height: '28px', fontSize: '11.5px' }}
                        onClick={() => setAddingAccount((v) => !v)}
                      >
                        <Plus size={12} /> 新增帳號
                      </button>
                      {gdriveStatus.activeAccountId && (
                        <button
                          type="button"
                          className="btn btn-danger-soft"
                          style={{ height: '28px', fontSize: '11.5px' }}
                          onClick={() =>
                            void handleRemoveAccount(gdriveStatus.activeAccountId!)
                          }
                        >
                          <Trash2 size={12} /> 移除此帳號
                        </button>
                      )}
                      <button
                        type="button"
                        className="btn btn-danger-soft"
                        style={{ height: '28px', fontSize: '11.5px' }}
                        onClick={() => void handleLogoutAll()}
                      >
                        <LogOut size={12} /> 全部登出
                      </button>
                    </div>
                  </div>

                  {(gdriveStatus.accounts ?? []).length > 1 && (
                    <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexWrap: 'wrap', paddingTop: '6px', borderTop: '1px solid var(--border-subtle)' }}>
                      <span style={{ fontSize: '11.5px', color: 'var(--text-muted)' }}>切換已登入帳號：</span>
                      {(gdriveStatus.accounts ?? []).map((acc) => (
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
                </div>
              )}

              {(!gdriveStatus?.signedIn || addingAccount) && (
                <form
                  onSubmit={(e) => void handleGdriveLogin(e)}
                  className="panel-box"
                  style={{ display: 'grid', gap: '10px' }}
                >
                  <div style={{ fontSize: '12.5px', color: 'var(--text-secondary)', lineHeight: 1.55 }}>
                    使用自訂 Google Cloud OAuth 2.0 PKCE 直連官方 API，憑證僅存放於本機加密儲存區。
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
                    <label>Client Secret（選填）</label>
                    <input
                      type="password"
                      placeholder="GOCSPX-..."
                      value={clientSecret}
                      onChange={(e) => setClientSecret(e.target.value)}
                      className="input-control mono"
                    />
                  </div>
                  <div style={{ display: 'flex', justifyContent: 'flex-end', gap: '8px' }}>
                    {gdriveStatus?.signedIn && (
                      <button
                        type="button"
                        className="btn"
                        onClick={() => setAddingAccount(false)}
                      >
                        取消
                      </button>
                    )}
                    <button type="submit" className="btn btn-primary" disabled={loggingIn}>
                      {loggingIn ? <Loader2 size={14} /> : <LogIn size={14} />}
                      {loggingIn ? '請在瀏覽器完成授權...' : '使用 Google 帳號安全登入'}
                    </button>
                  </div>
                </form>
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
};
