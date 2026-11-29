import React, { useEffect, useRef, useState } from 'react';
import {
  Download,
  FolderOpen,
  HardDrive,
  Loader2,
  MonitorCheck,
  Plus,
  RefreshCw,
  Save,
  ShieldAlert,
  Sparkles,
  Trash2,
  Upload,
  X,
  Zap,
} from 'lucide-react';
import { fluxClient, getLabStreamUrl, isTauriRuntime } from '../../ipc/client';
import { CloudFolderPicker } from '../common/CloudFolderPicker';
import type {
  AppUpdateInfo,
  AutoRouteRule,
  AutoUploadTarget,
  DiskSpaceInfo,
  DuplicateAction,
  EngineSettings,
  WebDavProfile,
} from '../../ipc/types';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { formatBytes } from '../../utils/format';

export const SettingsModal: React.FC = () => {
  const open = useDownloadStore((s) => s.settingsModalOpen);
  const settings = useDownloadStore((s) => s.settings);
  const platform = useDownloadStore((s) => s.platform);
  const mediaTools = useDownloadStore((s) => s.mediaTools);
  const installingMediaTools = useDownloadStore((s) => s.installingMediaTools);
  const uiStyle = useDownloadStore((s) => s.uiStyle);
  const setUiStyle = useDownloadStore((s) => s.setUiStyle);
  const telemetryIntervalMs = useDownloadStore((s) => s.telemetryIntervalMs);
  const setTelemetryIntervalMs = useDownloadStore((s) => s.setTelemetryIntervalMs);
  const setOpen = useDownloadStore((s) => s.setSettingsModalOpen);
  const saveSettings = useDownloadStore((s) => s.saveSettings);
  const installMediaTools = useDownloadStore((s) => s.installMediaTools);
  const refreshMediaTools = useDownloadStore((s) => s.refreshMediaTools);
  const addTask = useDownloadStore((s) => s.addTask);

  const [form, setForm] = useState<EngineSettings | null>(null);
  const [speedMb, setSpeedMb] = useState<number>(0);
  const [autostart, setAutostart] = useState<boolean>(false);
  const [toolErr, setToolErr] = useState<string | null>(null);
  const [diskInfo, setDiskInfo] = useState<DiskSpaceInfo | null>(null);
  const [backupPass, setBackupPass] = useState('');
  const [backupMsg, setBackupMsg] = useState<string | null>(null);
  const [backupErr, setBackupErr] = useState<string | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateInfo, setUpdateInfo] = useState<AppUpdateInfo | null>(null);
  const [updateErr, setUpdateErr] = useState<string | null>(null);
  const [webdavProfiles, setWebdavProfiles] = useState<WebDavProfile[]>([]);
  const backupFileRef = useRef<HTMLInputElement | null>(null);

  const inTauri = isTauriRuntime();

  useEffect(() => {
    if (open && settings) {
      setForm({ ...settings });
      setSpeedMb(
        settings.globalSpeedLimitBps > 0
          ? Math.round((settings.globalSpeedLimitBps / 1_048_576) * 10) / 10
          : 0,
      );
      setToolErr(null);
      setBackupMsg(null);
      setBackupErr(null);
      void refreshMediaTools().catch(() => {});
      if (inTauri) {
        void fluxClient
          .getAutostartEnabled()
          .then(setAutostart)
          .catch(() => {});
        void fluxClient
          .getDiskSpaceInfo(settings.defaultSaveDir)
          .then(setDiskInfo)
          .catch(() => {});
        void fluxClient
          .webdavListProfiles()
          .then(setWebdavProfiles)
          .catch(() => {});
      }
    }
  }, [open, settings, inTauri, refreshMediaTools]);

  if (!open || !form) return null;

  const handlePickFolder = async () => {
    const picked = await fluxClient.pickFolder(form.defaultSaveDir);
    if (picked) {
      setForm({ ...form, defaultSaveDir: picked });
      if (inTauri) {
        void fluxClient.getDiskSpaceInfo(picked).then(setDiskInfo).catch(() => {});
      }
    }
  };

  const handleAddRule = () => {
    const rule: AutoRouteRule = {
      id: `rule_${Date.now()}`,
      name: '',
      enabled: true,
      domainPattern: '',
      extPattern: '',
      keyword: '',
      targetDir: form.defaultSaveDir,
      autoUpload: null,
    };
    setForm({ ...form, routeRules: [...(form.routeRules ?? []), rule] });
  };

  const handleUpdateRule = (id: string, patch: Partial<AutoRouteRule>) => {
    setForm({
      ...form,
      routeRules: (form.routeRules ?? []).map((r) => (r.id === id ? { ...r, ...patch } : r)),
    });
  };

  const handleDeleteRule = (id: string) => {
    setForm({
      ...form,
      routeRules: (form.routeRules ?? []).filter((r) => r.id !== id),
    });
  };

  const handlePickRuleFolder = async (id: string, currentDir: string) => {
    const picked = await fluxClient.pickFolder(currentDir || form.defaultSaveDir);
    if (picked) {
      handleUpdateRule(id, { targetDir: picked });
    }
  };

  const handleExportBackup = async () => {
    setBackupErr(null);
    setBackupMsg(null);
    try {
      const json = await fluxClient.exportBackupBundle(backupPass || undefined);
      const blob = new Blob([json], { type: 'application/json;charset=utf-8' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = `fluxget-backup-${new Date().toISOString().slice(0, 10)}.fluxbackup`;
      a.click();
      URL.revokeObjectURL(url);
      setBackupMsg(
        backupPass.trim()
          ? '已匯出加密設定備份檔 (.fluxbackup)！'
          : '已匯出設定備份檔 (.fluxbackup)！',
      );
    } catch (e) {
      setBackupErr(e instanceof Error ? e.message : String(e));
    }
  };

  const handleImportBackup = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    setBackupErr(null);
    setBackupMsg(null);
    try {
      const raw = await file.text();
      const res = await fluxClient.importBackupBundle(raw, backupPass || undefined);
      const fresh = await fluxClient.getSettings();
      await saveSettings(fresh);
      setForm(fresh);
      setBackupMsg(
        `還原成功！已匯入 ${res.rulesCount} 條分類規則與 ${res.webdavCount} 組 WebDAV 伺服器設定。`,
      );
    } catch (err) {
      setBackupErr(err instanceof Error ? err.message : String(err));
    }
  };

  const handleToggleAutostart = async (checked: boolean) => {
    setAutostart(checked);
    try {
      const actual = await fluxClient.setAutostartEnabled(checked);
      setAutostart(actual);
    } catch {
      // ignore if dev runtime doesn't allow registry write
    }
  };

  const handleInstallTools = async () => {
    setToolErr(null);
    try {
      await installMediaTools();
    } catch (e) {
      setToolErr(e instanceof Error ? e.message : String(e));
    }
  };

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    await saveSettings({
      ...form,
      globalSpeedLimitBps: Math.round(speedMb * 1_048_576),
    });
    setOpen(false);
  };

  return (
    <div className="modal-backdrop" onClick={() => setOpen(false)}>
      <div className="modal-card" style={{ width: 'min(670px, 96vw)' }} onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2>引擎偏好設定、影音核心與系統診斷</h2>
          <button type="button" className="btn btn-icon btn-ghost" onClick={() => setOpen(false)}>
            <X size={16} />
          </button>
        </div>

        <form onSubmit={(e) => void handleSave(e)}>
          <div className="modal-body">
            <div className="form-field">
              <label>
                <span>預設下載根目錄</span>
                {diskInfo?.freeBytes !== null && diskInfo?.freeBytes !== undefined && (
                  <span
                    className="num-tabular"
                    style={{
                      fontSize: '11.5px',
                      color: diskInfo.lowSpace ? 'var(--status-danger)' : 'var(--text-secondary)',
                      display: 'inline-flex',
                      alignItems: 'center',
                      gap: '4px',
                    }}
                  >
                    <HardDrive size={11} />
                    剩餘空間：{formatBytes(diskInfo.freeBytes)}
                    {diskInfo.lowSpace ? '（空間偏低）' : ''}
                  </span>
                )}
              </label>
              <div style={{ display: 'flex', gap: '8px' }}>
                <input
                  type="text"
                  value={form.defaultSaveDir}
                  onChange={(e) => setForm({ ...form, defaultSaveDir: e.target.value })}
                  className="input-control mono"
                />
                {inTauri && (
                  <button type="button" className="btn" onClick={() => void handlePickFolder()}>
                    <FolderOpen size={14} /> 瀏覽...
                  </button>
                )}
              </div>
            </div>

            <div className="form-row-2">
              <div className="form-field">
                <label>
                  <span>預設單任務線程數 (1 ～ 64)</span>
                  <span className="num-tabular">{form.defaultMaxConnections}</span>
                </label>
                <input
                  type="range"
                  min={1}
                  max={64}
                  value={form.defaultMaxConnections}
                  onChange={(e) =>
                    setForm({ ...form, defaultMaxConnections: Number(e.target.value) })
                  }
                  className="range-slider"
                />
              </div>

              <div className="form-field">
                <label>
                  <span>同網域總連線池上限 (HostPool 防封鎖)</span>
                  <span className="num-tabular">{form.perHostConnectionCap}</span>
                </label>
                <input
                  type="range"
                  min={2}
                  max={64}
                  value={form.perHostConnectionCap}
                  onChange={(e) =>
                    setForm({ ...form, perHostConnectionCap: Number(e.target.value) })
                  }
                  className="range-slider"
                />
              </div>
            </div>

            <div className="form-row-2">
              <div className="form-field">
                <label>最大同時下載任務數 (佇列併發)</label>
                <input
                  type="number"
                  min={1}
                  max={16}
                  value={form.maxConcurrentTasks}
                  onChange={(e) =>
                    setForm({
                      ...form,
                      maxConcurrentTasks: Math.max(1, Math.min(16, Number(e.target.value))),
                    })
                  }
                  className="input-control num-tabular"
                />
              </div>
              <div className="form-field">
                <label>全域總速度上限 (MB/s，0 = 全速不限制)</label>
                <input
                  type="number"
                  min={0}
                  step={0.5}
                  value={speedMb}
                  onChange={(e) => setSpeedMb(Math.max(0, Number(e.target.value)))}
                  className="input-control num-tabular"
                />
              </div>
            </div>

            <div className="form-row-2">
              <div className="form-field">
                <label>介面顯示語言 (Language / 多語系即時切換)</label>
                <select
                  value={form.language ?? 'zh-TW'}
                  onChange={(e) => setForm({ ...form, language: e.target.value })}
                  className="select-control"
                >
                  <option value="zh-TW">繁體中文 (台灣)</option>
                  <option value="zh-CN">简体中文</option>
                  <option value="en">English</option>
                </select>
              </div>
              <div className="form-field">
                <label>網路異常自動重試次數 (指數退避 3s→9s→27s)</label>
                <select
                  value={String(form.autoRetryCount ?? 2)}
                  onChange={(e) =>
                    setForm({ ...form, autoRetryCount: Number(e.target.value) })
                  }
                  className="select-control"
                >
                  <option value="0">不自動重試 (0 次)</option>
                  <option value="1">重試 1 次</option>
                  <option value="2">重試 2 次（推薦）</option>
                  <option value="3">重試 3 次</option>
                  <option value="5">重試 5 次</option>
                </select>
              </div>
            </div>

            <div className="form-row-2">
              <div className="form-field">
                <label>偵測到同名重複檔案時的處理方式</label>
                <select
                  value={form.duplicateAction ?? 'rename'}
                  onChange={(e) =>
                    setForm({ ...form, duplicateAction: e.target.value as DuplicateAction })
                  }
                  className="select-control"
                >
                  <option value="rename">自動更名例如 file (1).zip（推薦）</option>
                  <option value="overwrite">直接覆蓋既有舊檔</option>
                  <option value="skip">略過並回報重複檔案提示</option>
                </select>
              </div>
              <div className="form-field">
                <label>已完成任務清單保留天數（僅清紀錄，不刪檔案）</label>
                <select
                  value={String(form.completedRetentionDays ?? 0)}
                  onChange={(e) =>
                    setForm({ ...form, completedRetentionDays: Number(e.target.value) })
                  }
                  className="select-control"
                >
                  <option value="0">永久保留（不自動清理）</option>
                  <option value="7">自動清理超過 7 天的完成紀錄</option>
                  <option value="30">自動清理超過 30 天的完成紀錄</option>
                  <option value="90">自動清理超過 90 天的完成紀錄</option>
                </select>
              </div>
            </div>

            <div className="form-field">
              <label>視覺介面版面設計風格 (UI Layout & Theme Style)</label>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: '10px' }}>
                <button
                  type="button"
                  className={`btn ${uiStyle === 'apple' ? 'btn-primary' : ''}`}
                  style={{
                    height: '42px',
                    justifyContent: 'flex-start',
                    padding: '0 12px',
                    borderRadius: '10px',
                    textAlign: 'left',
                  }}
                  onClick={() => setUiStyle('apple')}
                >
                  <span style={{ fontSize: '18px', marginRight: '6px' }}>🍎</span>
                  <div>
                    <div style={{ fontWeight: 600, fontSize: '12.5px' }}>Apple macOS 風格</div>
                    <div style={{ fontSize: '10.5px', opacity: 0.8 }}>交通燈視窗、毛玻璃、膠囊分段、SF Pro</div>
                  </div>
                </button>

                <button
                  type="button"
                  className={`btn ${uiStyle === 'fluent' ? 'btn-primary' : ''}`}
                  style={{
                    height: '42px',
                    justifyContent: 'flex-start',
                    padding: '0 12px',
                    borderRadius: '10px',
                    textAlign: 'left',
                  }}
                  onClick={() => setUiStyle('fluent')}
                >
                  <span style={{ fontSize: '18px', marginRight: '6px' }}>🪟</span>
                  <div>
                    <div style={{ fontWeight: 600, fontSize: '12.5px' }}>Windows 11 Fluent</div>
                    <div style={{ fontSize: '10.5px', opacity: 0.8 }}>微軟原生 Mica 雲母、標準控制項</div>
                  </div>
                </button>
              </div>
            </div>

            <div className="form-field">
              <label>下載數據條與即時速度更新頻率（狀態變更仍會即時同步）</label>
              <select
                value={String(telemetryIntervalMs)}
                onChange={(e) => setTelemetryIntervalMs(Number(e.target.value))}
                className="input-control"
              >
                <option value="1000">每 1 秒更新一次（預設・視覺平順不閃爍）</option>
                <option value="500">每 0.5 秒更新一次（2 Hz・流暢平衡）</option>
                <option value="250">每 0.25 秒更新一次（4 Hz・高頻即時）</option>
                <option value="100">每 0.1 秒更新一次（10 Hz・極速微觀監控）</option>
                <option value="2000">每 2 秒更新一次（低干擾省資源）</option>
                <option value="3000">每 3 秒更新一次（極致省電）</option>
              </select>
            </div>

            <div
              style={{
                display: 'grid',
                gap: '8px',
                padding: '11px 12px',
                borderRadius: '8px',
                background: 'var(--bg-sidebar)',
                border: '1px solid var(--border-subtle)',
                fontSize: '12.5px',
              }}
            >
              <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
                <input
                  type="checkbox"
                  checked={form.gradualRampUp}
                  onChange={(e) => setForm({ ...form, gradualRampUp: e.target.checked })}
                />
                啟用「階梯式平滑升檔 (1 → 4 → 8 → 16 → 32 → 64)」防 WAF 封鎖機制（強烈推薦）
              </label>
              <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
                <input
                  type="checkbox"
                  checked={form.smartSizeQuota}
                  onChange={(e) => setForm({ ...form, smartSizeQuota: e.target.checked })}
                />
                啟用「依檔案大小自動配額」（小檔免除多餘 TLS 交握，大檔自動拉滿併發）
              </label>
              <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
                <input
                  type="checkbox"
                  checked={form.autoCategorize}
                  onChange={(e) => setForm({ ...form, autoCategorize: e.target.checked })}
                />
                依副檔名自動歸檔至子資料夾 (Compressed / Videos / Programs / DiskImages)
              </label>
              <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
                <input
                  type="checkbox"
                  checked={form.clipboardMonitor}
                  onChange={(e) => setForm({ ...form, clipboardMonitor: e.target.checked })}
                />
                視窗取得焦點時自動偵測剪貼簿下載／影音連結並提示建立任務
              </label>
              {inTauri && (
                <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={autostart}
                    onChange={(e) => void handleToggleAutostart(e.target.checked)}
                  />
                  開機自動啟動 FluxGet（最小化常駐系統匣）
                </label>
              )}
              <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
                <input
                  type="checkbox"
                  checked={Boolean(form.autoExtract)}
                  onChange={(e) => setForm({ ...form, autoExtract: e.target.checked })}
                />
                下載完成自動解壓縮 (.zip / .tar.gz / .tgz / .7z 至同名資料夾)
              </label>
              {form.autoExtract && (
                <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer', paddingLeft: '22px', color: 'var(--text-secondary)' }}>
                  <input
                    type="checkbox"
                    checked={Boolean(form.autoExtractDeleteArchive)}
                    onChange={(e) => setForm({ ...form, autoExtractDeleteArchive: e.target.checked })}
                  />
                  解壓縮成功後自動刪除原壓縮檔（節省磁碟空間）
                </label>
              )}
              <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
                <input
                  type="checkbox"
                  checked={form.soundOnComplete ?? true}
                  onChange={(e) => setForm({ ...form, soundOnComplete: e.target.checked })}
                />
                任務下載完成時播放柔和提示音效（支援無聲勿擾模式切換）
              </label>
              <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
                <input
                  type="checkbox"
                  checked={Boolean(form.quietMode)}
                  onChange={(e) => setForm({ ...form, quietMode: e.target.checked })}
                />
                啟用靜音勿擾模式（暫停完成音效與右下角完成彈窗提示）
              </label>
              <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
                <input
                  type="checkbox"
                  checked={Boolean(form.alwaysMinimizeToTray)}
                  onChange={(e) =>
                    setForm({ ...form, alwaysMinimizeToTray: e.target.checked })
                  }
                />
                點擊右上角關閉按鈕 (X) 時總是縮小到右下角系統列常駐（未勾選＝僅於下載進行中才縮到系統列）
              </label>
            </div>

            <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '8px' }}>
              <div className="panel-box-header" style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
                <Upload size={13} />
                <span>下載完成自動備份上傳目標（永遠保留本機檔案）</span>
              </div>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: '8px' }}>
                <div className="form-field" style={{ marginBottom: 0 }}>
                  <label>備份通道</label>
                  <select
                    className="select-control"
                    value={form.autoUploadTarget?.kind ?? ''}
                    onChange={(e) => {
                      const kind = e.target.value;
                      if (!kind) {
                        setForm({ ...form, autoUploadTarget: null });
                      } else {
                        const prev: AutoUploadTarget = form.autoUploadTarget ?? { kind };
                        setForm({
                          ...form,
                          autoUploadTarget: {
                            ...prev,
                            kind,
                            profileId: prev.profileId || webdavProfiles[0]?.id || '',
                          },
                        });
                      }
                    }}
                  >
                    <option value="">不自動備份（僅本機儲存）</option>
                    <option value="webdav">WebDAV / Rclone Google Drive</option>
                    <option value="gdrive">Google Drive API（自訂 OAuth）</option>
                    <option value="smb">SMB 網路芳鄰（\\NAS\分享資料夾）</option>
                  </select>
                </div>

                {form.autoUploadTarget?.kind === 'webdav' && (
                  <div className="form-field" style={{ marginBottom: 0 }}>
                    <label>WebDAV / Rclone 設定檔</label>
                    <select
                      className="select-control"
                      value={form.autoUploadTarget.profileId ?? ''}
                      onChange={(e) =>
                        setForm({
                          ...form,
                          autoUploadTarget: { ...form.autoUploadTarget!, profileId: e.target.value },
                        })
                      }
                    >
                      <option value="">-- 請選擇遠端設定檔 --</option>
                      {webdavProfiles.map((p) => (
                        <option key={p.id} value={p.id}>
                          {p.name} ({p.id})
                        </option>
                      ))}
                    </select>
                  </div>
                )}

                {form.autoUploadTarget?.kind === 'gdrive' && (
                  <div className="form-field" style={{ marginBottom: 0, display: 'grid', gap: '8px' }}>
                    <label>Google Drive 資料夾 ID（選填，留空傳至根目錄）</label>
                    <input
                      type="text"
                      className="input-control mono"
                      placeholder="例如 1A2B3C... 或留空"
                      value={form.autoUploadTarget.remoteDir ?? ''}
                      onChange={(e) =>
                        setForm({
                          ...form,
                          autoUploadTarget: { ...form.autoUploadTarget!, remoteDir: e.target.value },
                        })
                      }
                    />
                    <CloudFolderPicker
                      targetKey="gdrive"
                      value={form.autoUploadTarget.remoteDir ?? ''}
                      onSelect={(p) =>
                        setForm({
                          ...form,
                          autoUploadTarget: { ...form.autoUploadTarget!, remoteDir: p },
                        })
                      }
                    />
                  </div>
                )}

                {form.autoUploadTarget?.kind === 'smb' && (
                  <div className="form-field" style={{ marginBottom: 0 }}>
                    <label>SMB 設定檔或目標路徑</label>
                    <select
                      className="select-control"
                      value={form.autoUploadTarget.profileId ?? ''}
                      onChange={(e) =>
                        setForm({
                          ...form,
                          autoUploadTarget: { ...form.autoUploadTarget!, profileId: e.target.value },
                        })
                      }
                    >
                      <option value="">-- 手動輸入路徑 --</option>
                      {(form.smbProfiles ?? []).map((p) => (
                        <option key={p.id} value={p.id}>
                          {p.name || p.id} ({p.path})
                        </option>
                      ))}
                    </select>
                  </div>
                )}
              </div>

              {form.autoUploadTarget?.kind === 'smb' && !form.autoUploadTarget.profileId && (
                <div className="form-field" style={{ marginBottom: 0 }}>
                  <label>SMB 目標路徑（UNC 或已掛載磁碟機）</label>
                  <input
                    type="text"
                    className="input-control mono"
                    placeholder="\\192.168.1.10\Backup 或 Z:\Backup"
                    value={form.autoUploadTarget.smbPath ?? ''}
                    onChange={(e) =>
                      setForm({
                        ...form,
                        autoUploadTarget: { ...form.autoUploadTarget!, smbPath: e.target.value },
                      })
                    }
                  />
                </div>
              )}

              {form.autoUploadTarget?.kind === 'smb' && form.autoUploadTarget.profileId && (
                <div className="form-field" style={{ marginBottom: 0, display: 'grid', gap: '8px' }}>
                  <label>SMB 子資料夾覆寫（選填，留空存至設定檔根路徑）</label>
                  <input
                    type="text"
                    className="input-control mono"
                    placeholder="例如 Downloads\Videos"
                    value={form.autoUploadTarget.smbPath ?? ''}
                    onChange={(e) =>
                      setForm({
                        ...form,
                        autoUploadTarget: { ...form.autoUploadTarget!, smbPath: e.target.value },
                      })
                    }
                  />
                  <CloudFolderPicker
                    targetKey={`smb:${form.autoUploadTarget.profileId}`}
                    value={form.autoUploadTarget.smbPath ?? ''}
                    onSelect={(p) =>
                      setForm({
                        ...form,
                        autoUploadTarget: { ...form.autoUploadTarget!, smbPath: p },
                      })
                    }
                  />
                </div>
              )}

              {form.autoUploadTarget?.kind === 'webdav' && (
                <div className="form-field" style={{ marginBottom: 0, display: 'grid', gap: '8px' }}>
                  <label>遠端目標資料夾路徑</label>
                  <input
                    type="text"
                    className="input-control mono"
                    placeholder="/FluxGetBackup"
                    value={form.autoUploadTarget.remoteDir ?? ''}
                    onChange={(e) =>
                      setForm({
                        ...form,
                        autoUploadTarget: { ...form.autoUploadTarget!, remoteDir: e.target.value },
                      })
                    }
                  />
                  {form.autoUploadTarget.profileId && (
                    <CloudFolderPicker
                      targetKey={`webdav:${form.autoUploadTarget.profileId}`}
                      value={form.autoUploadTarget.remoteDir ?? ''}
                      onSelect={(p) =>
                        setForm({
                          ...form,
                          autoUploadTarget: { ...form.autoUploadTarget!, remoteDir: p },
                        })
                      }
                    />
                  )}
                </div>
              )}

              {form.autoUploadTarget?.kind === 'smb' && !form.autoUploadTarget.profileId && (
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: '8px' }}>
                  <div className="form-field" style={{ marginBottom: 0 }}>
                    <label>SMB 帳號（選填，若本機已登入可留空）</label>
                    <input
                      type="text"
                      className="input-control"
                      placeholder="NAS 使用者名稱"
                      value={form.autoUploadTarget.smbUsername ?? ''}
                      onChange={(e) =>
                        setForm({
                          ...form,
                          autoUploadTarget: { ...form.autoUploadTarget!, smbUsername: e.target.value },
                        })
                      }
                    />
                  </div>
                  <div className="form-field" style={{ marginBottom: 0 }}>
                    <label>SMB 密碼（選填，DPAPI 加密儲存）</label>
                    <input
                      type="password"
                      className="input-control"
                      placeholder="密碼"
                      value={form.autoUploadTarget.smbPassword ?? ''}
                      onChange={(e) =>
                        setForm({
                          ...form,
                          autoUploadTarget: { ...form.autoUploadTarget!, smbPassword: e.target.value },
                        })
                      }
                    />
                  </div>
                </div>
              )}
            </div>

            <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '8px' }}>
              <div className="panel-box-header">
                <span>SMB 網路芳鄰常用設定檔（供懸浮選單與自動備份快速點選）</span>
                <button
                  type="button"
                  className="btn"
                  style={{ height: '26px', fontSize: '11.5px' }}
                  onClick={() => {
                    const nextList = [
                      ...(form.smbProfiles ?? []),
                      {
                        id: `smb_${Date.now()}`,
                        name: '',
                        path: '',
                        username: '',
                        password: '',
                      },
                    ];
                    setForm({ ...form, smbProfiles: nextList });
                  }}
                >
                  <Plus size={12} /> 新增 SMB 設定檔
                </button>
              </div>
              {(form.smbProfiles ?? []).length === 0 ? (
                <div style={{ color: 'var(--text-muted)' }}>
                  尚未建立常用 SMB 設定檔，新增後即可於瀏覽器懸浮按鈕一鍵上傳至此 NAS／共用資料夾。
                </div>
              ) : (
                <div style={{ display: 'grid', gap: '8px' }}>
                  {(form.smbProfiles ?? []).map((smb, idx) => (
                    <div
                      key={smb.id}
                      style={{
                        display: 'grid',
                        gridTemplateColumns: '1fr 1.6fr 0.9fr 0.9fr auto',
                        gap: '6px',
                        alignItems: 'center',
                      }}
                    >
                      <input
                        type="text"
                        className="input-control"
                        placeholder="名稱（如 家用NAS）"
                        value={smb.name}
                        onChange={(e) => {
                          const next = [...(form.smbProfiles ?? [])];
                          next[idx] = { ...smb, name: e.target.value };
                          setForm({ ...form, smbProfiles: next });
                        }}
                      />
                      <input
                        type="text"
                        className="input-control mono"
                        placeholder="\\192.168.1.10\Media"
                        value={smb.path}
                        onChange={(e) => {
                          const next = [...(form.smbProfiles ?? [])];
                          next[idx] = { ...smb, path: e.target.value };
                          setForm({ ...form, smbProfiles: next });
                        }}
                      />
                      <input
                        type="text"
                        className="input-control"
                        placeholder="帳號(選填)"
                        value={smb.username ?? ''}
                        onChange={(e) => {
                          const next = [...(form.smbProfiles ?? [])];
                          next[idx] = { ...smb, username: e.target.value };
                          setForm({ ...form, smbProfiles: next });
                        }}
                      />
                      <input
                        type="password"
                        className="input-control"
                        placeholder="密碼(DPAPI)"
                        value={smb.password ?? ''}
                        onChange={(e) => {
                          const next = [...(form.smbProfiles ?? [])];
                          next[idx] = { ...smb, password: e.target.value };
                          setForm({ ...form, smbProfiles: next });
                        }}
                      />
                      <button
                        type="button"
                        className="btn"
                        title="刪除此 SMB 設定檔"
                        onClick={() => {
                          const next = (form.smbProfiles ?? []).filter((p) => p.id !== smb.id);
                          setForm({ ...form, smbProfiles: next });
                        }}
                      >
                        <Trash2 size={13} />
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>

            <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '8px' }}>
              <div className="panel-box-header">
                <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer', margin: 0 }}>
                  <input
                    type="checkbox"
                    checked={Boolean(form.watchFolderEnabled)}
                    onChange={(e) => setForm({ ...form, watchFolderEnabled: e.target.checked })}
                  />
                  <span>資料夾監看自動匯入（自動偵測 .torrent 與 .fluxurls.txt）</span>
                </label>
              </div>
              {form.watchFolderEnabled && (
                <div style={{ display: 'flex', gap: '8px' }}>
                  <input
                    type="text"
                    className="input-control mono"
                    placeholder="選擇要監看的本機資料夾..."
                    value={form.watchFolderDir ?? ''}
                    onChange={(e) => setForm({ ...form, watchFolderDir: e.target.value })}
                  />
                  {inTauri && (
                    <button
                      type="button"
                      className="btn"
                      onClick={() => {
                        void fluxClient.pickFolder(form.watchFolderDir || form.defaultSaveDir).then((p) => {
                          if (p) setForm((prev) => (prev ? { ...prev, watchFolderDir: p } : prev));
                        });
                      }}
                    >
                      <FolderOpen size={14} /> 瀏覽...
                    </button>
                  )}
                </div>
              )}
            </div>

            <div className="form-row-2">
              <div className="form-field">
                <label>下載完成 Webhook 通知網址 (Discord / 通用 JSON)</label>
                <input
                  type="text"
                  placeholder="https://discord.com/api/webhooks/..."
                  value={form.webhookUrl ?? ''}
                  onChange={(e) => setForm({ ...form, webhookUrl: e.target.value })}
                  className="input-control mono"
                />
              </div>
              <div className="form-field">
                <label>下載完成後執行自訂腳本 (.ps1 / .bat)</label>
                <input
                  type="text"
                  placeholder="C:\Scripts\post-download.ps1"
                  value={form.postDownloadScript ?? ''}
                  onChange={(e) => setForm({ ...form, postDownloadScript: e.target.value })}
                  className="input-control mono"
                />
              </div>
            </div>

            <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '8px' }}>
              <div className="panel-box-header">
                <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer', margin: 0 }}>
                  <input
                    type="checkbox"
                    checked={Boolean(form.scheduleEnabled)}
                    onChange={(e) => setForm({ ...form, scheduleEnabled: e.target.checked })}
                  />
                  <span>分時段排程器與動態限速（離峰全速／尖峰自動降速）</span>
                </label>
              </div>
              {form.scheduleEnabled && (
                <div style={{ display: 'grid', gap: '8px' }}>
                  <div className="form-row-2">
                    <div className="form-field">
                      <label>離峰開始時間 (0～23 時)</label>
                      <input
                        type="number"
                        min={0}
                        max={23}
                        className="input-control num-tabular"
                        value={form.scheduleStartHour ?? 1}
                        onChange={(e) =>
                          setForm({
                            ...form,
                            scheduleStartHour: Math.max(0, Math.min(23, Number(e.target.value))),
                          })
                        }
                      />
                    </div>
                    <div className="form-field">
                      <label>離峰結束時間 (0～23 時)</label>
                      <input
                        type="number"
                        min={0}
                        max={23}
                        className="input-control num-tabular"
                        value={form.scheduleEndHour ?? 7}
                        onChange={(e) =>
                          setForm({
                            ...form,
                            scheduleEndHour: Math.max(0, Math.min(23, Number(e.target.value))),
                          })
                        }
                      />
                    </div>
                  </div>
                  <div className="form-row-2">
                    <div className="form-field">
                      <label>離峰限速 (MB/s，0 = 全速不限)</label>
                      <input
                        type="number"
                        min={0}
                        step={0.5}
                        className="input-control num-tabular"
                        value={Math.round(((form.scheduleOffpeakLimitBps ?? 0) / 1_048_576) * 10) / 10}
                        onChange={(e) =>
                          setForm({
                            ...form,
                            scheduleOffpeakLimitBps: Math.round(
                              Math.max(0, Number(e.target.value)) * 1_048_576,
                            ),
                          })
                        }
                      />
                    </div>
                    <div className="form-field">
                      <label>尖峰時段限速 (MB/s，0 = 不限)</label>
                      <input
                        type="number"
                        min={0}
                        step={0.5}
                        className="input-control num-tabular"
                        value={
                          Math.round(
                            ((form.schedulePeakLimitBps ?? 5 * 1024 * 1024) / 1_048_576) * 10,
                          ) / 10
                        }
                        onChange={(e) =>
                          setForm({
                            ...form,
                            schedulePeakLimitBps: Math.round(
                              Math.max(0, Number(e.target.value)) * 1_048_576,
                            ),
                          })
                        }
                      />
                    </div>
                  </div>
                  <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
                    <input
                      type="checkbox"
                      checked={form.scheduleAutoResume ?? true}
                      onChange={(e) =>
                        setForm({ ...form, scheduleAutoResume: e.target.checked })
                      }
                    />
                    進入離峰時段時自動繼續所有暫停中的下載任務
                  </label>
                </div>
              )}
            </div>

            <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '8px' }}>
              <div className="panel-box-header">
                <span>自動分類規則引擎（依網域／副檔名／關鍵字自動歸檔）</span>
                <button
                  type="button"
                  className="btn"
                  style={{ height: '26px', fontSize: '11.5px' }}
                  onClick={handleAddRule}
                >
                  <Plus size={12} /> 新增規則
                </button>
              </div>
              {(form.routeRules ?? []).length === 0 ? (
                <div style={{ color: 'var(--text-muted)', fontSize: '11.5px' }}>
                  尚未設定自訂規則（將依預設「自動分類」子資料夾存放）。可點右側「新增規則」指定例如 <code>iso</code> 存至 D 槽。
                </div>
              ) : (
                <div style={{ display: 'grid', gap: '6px' }}>
                  {(form.routeRules ?? []).map((rule) => (
                    <div
                      key={rule.id}
                      style={{
                        display: 'grid',
                        gridTemplateColumns: '22px 1fr 1fr 1fr 1.2fr 28px',
                        gap: '6px',
                        alignItems: 'center',
                      }}
                    >
                      <input
                        type="checkbox"
                        checked={rule.enabled}
                        onChange={(e) => handleUpdateRule(rule.id, { enabled: e.target.checked })}
                        title="啟用此規則"
                      />
                      <input
                        type="text"
                        className="input-control"
                        style={{ padding: '4px 6px', fontSize: '11.5px' }}
                        placeholder="網域 (如 bilibili.com)"
                        value={rule.domainPattern}
                        onChange={(e) =>
                          handleUpdateRule(rule.id, { domainPattern: e.target.value })
                        }
                      />
                      <input
                        type="text"
                        className="input-control"
                        style={{ padding: '4px 6px', fontSize: '11.5px' }}
                        placeholder="副檔名 (如 iso,img)"
                        value={rule.extPattern}
                        onChange={(e) =>
                          handleUpdateRule(rule.id, { extPattern: e.target.value })
                        }
                      />
                      <input
                        type="text"
                        className="input-control"
                        style={{ padding: '4px 6px', fontSize: '11.5px' }}
                        placeholder="檔名關鍵字"
                        value={rule.keyword}
                        onChange={(e) => handleUpdateRule(rule.id, { keyword: e.target.value })}
                      />
                      <div style={{ display: 'flex', gap: '4px' }}>
                        <input
                          type="text"
                          className="input-control mono"
                          style={{ padding: '4px 6px', fontSize: '11.5px' }}
                          placeholder="目標資料夾"
                          value={rule.targetDir}
                          onChange={(e) =>
                            handleUpdateRule(rule.id, { targetDir: e.target.value })
                          }
                        />
                        {inTauri && (
                          <button
                            type="button"
                            className="btn btn-icon"
                            style={{ width: '26px', height: '26px', flexShrink: 0 }}
                            title="選擇資料夾"
                            onClick={() => void handlePickRuleFolder(rule.id, rule.targetDir)}
                          >
                            <FolderOpen size={12} />
                          </button>
                        )}
                      </div>
                      <button
                        type="button"
                        className="btn btn-icon btn-danger-soft"
                        style={{ width: '26px', height: '26px' }}
                        title="刪除此規則"
                        onClick={() => handleDeleteRule(rule.id)}
                      >
                        <Trash2 size={12} />
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>

            {inTauri && (
              <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '8px' }}>
                <div className="panel-box-header">
                  <span>設定、分類規則與 WebDAV 伺服器一鍵備份／換機還原</span>
                </div>
                <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap', alignItems: 'center' }}>
                  <input
                    type="password"
                    className="input-control"
                    style={{ flex: 1, minWidth: '180px' }}
                    placeholder="選填保護密碼（填寫即加密整個備份檔）"
                    value={backupPass}
                    onChange={(e) => setBackupPass(e.target.value)}
                  />
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '30px', fontSize: '12px' }}
                    onClick={() => void handleExportBackup()}
                  >
                    <Download size={13} /> 匯出備份檔
                  </button>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '30px', fontSize: '12px' }}
                    onClick={() => backupFileRef.current?.click()}
                  >
                    <Upload size={13} /> 匯入還原
                  </button>
                  <input
                    ref={backupFileRef}
                    type="file"
                    accept=".fluxbackup,.json"
                    style={{ display: 'none' }}
                    onChange={(e) => void handleImportBackup(e)}
                  />
                </div>
                {backupErr && <div style={{ color: 'var(--status-danger)' }}>{backupErr}</div>}
                {backupMsg && <div style={{ color: 'var(--status-success)' }}>{backupMsg}</div>}
              </div>
            )}

            <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '8px' }}>
              <div className="panel-box-header">
                <span>YouTube / 各大影音平台解析核心 (`yt-dlp` + `ffmpeg`)</span>
                <button
                  type="button"
                  className="btn btn-primary"
                  style={{ height: '26px', fontSize: '11.5px' }}
                  disabled={installingMediaTools}
                  onClick={() => void handleInstallTools()}
                >
                  {installingMediaTools ? <Loader2 size={12} /> : <RefreshCw size={12} />}
                  {installingMediaTools ? '下載安裝中...' : '安裝 / 更新影音核心'}
                </button>
              </div>
              <div className="form-field" style={{ marginTop: '4px' }}>
                <label>瀏覽器 Cookie 一鍵同步（解決 B站大會員 4K / YouTube 會員或年齡限制）</label>
                <select
                  value={form.cookieBrowser ?? ''}
                  onChange={(e) => setForm({ ...form, cookieBrowser: e.target.value })}
                  className="select-control"
                >
                  <option value="">不讀取瀏覽器 Cookie（預設）</option>
                  <option value="chrome">Google Chrome 登入態</option>
                  <option value="edge">Microsoft Edge 登入態</option>
                  <option value="firefox">Mozilla Firefox 登入態（免關瀏覽器不鎖檔）</option>
                  <option value="brave">Brave 登入態</option>
                </select>
                <div style={{ fontSize: '11.5px', color: 'var(--text-muted)', marginTop: '4px' }}>
                  若 Chrome / Edge 開啟時鎖住 Cookie 資料庫，FluxGet 將自動降級免 Cookie 重試公開影片；若需下載會員／18+ 影片，可下方匯入 cookies.txt。
                </div>
              </div>
              <div className="form-field" style={{ marginTop: '4px' }}>
                <label>手動匯入 Netscape cookies.txt 檔案（優先於瀏覽器讀取，不受 Chrome 鎖定影響）</label>
                <div style={{ display: 'flex', gap: '8px' }}>
                  <input
                    type="text"
                    className="input-control mono"
                    placeholder="選填：C:\path\to\youtube_cookies.txt"
                    value={form.cookieFile ?? ''}
                    onChange={(e) => setForm({ ...form, cookieFile: e.target.value })}
                  />
                  {inTauri && (
                    <button
                      type="button"
                      className="btn"
                      onClick={() => {
                        void fluxClient.pickFiles(false).then((paths) => {
                          if (paths[0]) setForm({ ...form, cookieFile: paths[0] });
                        });
                      }}
                    >
                      <FolderOpen size={14} /> 選擇檔案
                    </button>
                  )}
                </div>
              </div>
              <div style={{ color: 'var(--text-secondary)', display: 'grid', gap: '4px' }}>
                <div>
                  <strong>yt-dlp：</strong>{' '}
                  {mediaTools?.ytDlpInstalled
                    ? `已安裝 (${mediaTools.ytDlpVersion ?? '就緒'})`
                    : '尚未安裝'}
                </div>
                <div>
                  <strong>ffmpeg：</strong>{' '}
                  {mediaTools?.ffmpegInstalled ? '已就緒 (支援 4K 音畫無損合併與 MP3 轉檔)' : '尚未安裝'}
                </div>
                <div>
                  <strong>存放目錄：</strong>{' '}
                  <span className="mono">{mediaTools?.binDir ?? '%LOCALAPPDATA%\\FluxGet\\bin'}</span>
                </div>
                {toolErr && <div style={{ color: 'var(--status-danger)' }}>{toolErr}</div>}
              </div>
            </div>

            <div className="panel-box" style={{ fontSize: '12px' }}>
              <div className="panel-box-header">
                <span>引擎壓力實測實驗室 (本機 127.0.0.1 高併發與 429 降檔驗證)</span>
              </div>
              <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap' }}>
                <button
                  type="button"
                  className="btn"
                  style={{ height: '28px', fontSize: '11.5px' }}
                  onClick={() => {
                    void addTask({
                      url: getLabStreamUrl('128mb-turbo'),
                      maxConnections: 16,
                      forceMaxConnections: true,
                      startImmediately: true,
                    });
                    setOpen(false);
                  }}
                >
                  <Zap size={12} /> 128 MB (16 線程動態切分)
                </button>
                <button
                  type="button"
                  className="btn"
                  style={{ height: '28px', fontSize: '11.5px' }}
                  onClick={() => {
                    void addTask({
                      url: getLabStreamUrl('256mb-extreme'),
                      maxConnections: 32,
                      forceMaxConnections: true,
                      startImmediately: true,
                    });
                    setOpen(false);
                  }}
                >
                  <Sparkles size={12} /> 256 MB (32 線程極速)
                </button>
                <button
                  type="button"
                  className="btn"
                  style={{ height: '28px', fontSize: '11.5px' }}
                  onClick={() => {
                    void addTask({
                      url: getLabStreamUrl('48mb-antiban'),
                      maxConnections: 24,
                      forceMaxConnections: true,
                      startImmediately: true,
                    });
                    setOpen(false);
                  }}
                >
                  <ShieldAlert size={12} /> 48 MB (HTTP 429 防封鎖降檔)
                </button>
              </div>
            </div>

            {platform && (
              <div className="panel-box" style={{ fontSize: '12px' }}>
                <div className="panel-box-header">
                  <span style={{ display: 'inline-flex', alignItems: 'center', gap: '6px' }}>
                    <MonitorCheck size={14} /> Windows 11 / Windows 10 相容性環境資訊
                  </span>
                  <span className="badge badge-accent">Bridge 127.0.0.1:{platform.bridgePort}</span>
                </div>
                <div style={{ color: 'var(--text-secondary)', display: 'grid', gap: '4px' }}>
                  <div>
                    <strong>執行環境：</strong> {platform.osDisplay}
                  </div>
                  <div>
                    <strong>視窗渲染策略：</strong> {platform.backdropStrategy}
                  </div>
                  <div>
                    <strong>零合併磁碟策略：</strong> {platform.sparseIoStrategy}
                  </div>
                  <div>
                    <strong>系統 Proxy 偵測：</strong> {platform.systemProxy ?? '直連 (未啟用系統代理)'}
                  </div>
                </div>
              </div>
            )}

            {inTauri && (
              <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '6px' }}>
                <div className="panel-box-header">
                  <span>版本資訊與線上檢查更新 (目前版本 v0.2.0)</span>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '26px', fontSize: '11.5px' }}
                    disabled={checkingUpdate}
                    onClick={() => {
                      setCheckingUpdate(true);
                      setUpdateErr(null);
                      void fluxClient
                        .checkAppUpdate()
                        .then(setUpdateInfo)
                        .catch((err) =>
                          setUpdateErr(err instanceof Error ? err.message : String(err)),
                        )
                        .finally(() => setCheckingUpdate(false));
                    }}
                  >
                    {checkingUpdate ? <Loader2 size={12} /> : <RefreshCw size={12} />}
                    {checkingUpdate ? '檢查中...' : '檢查最新版本'}
                  </button>
                </div>
                {updateErr && <div style={{ color: 'var(--status-danger)' }}>{updateErr}</div>}
                {updateInfo && (
                  <div style={{ color: updateInfo.hasUpdate ? 'var(--accent-text)' : 'var(--status-success)' }}>
                    {updateInfo.hasUpdate
                      ? `發現新版本 v${updateInfo.latestVersion}！請前往發布頁下載：${updateInfo.releaseUrl}`
                      : `目前已是最新版本 (v${updateInfo.currentVersion})`}
                  </div>
                )}
              </div>
            )}
          </div>

          <div className="modal-footer">
            <button type="button" className="btn" onClick={() => setOpen(false)}>
              取消
            </button>
            <button type="submit" className="btn btn-primary">
              <Save size={14} /> 儲存引擎設定
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};
