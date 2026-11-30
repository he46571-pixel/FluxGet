import React, { useRef, useState } from 'react';
import { Download, FolderOpen, Plus, Trash2, Upload } from 'lucide-react';
import { fluxClient } from '../../../ipc/client';
import type {
  AutoRouteRule,
  AutoUploadTarget,
  EngineSettings,
  WebDavProfile,
} from '../../../ipc/types';
import { CloudFolderPicker } from '../../common/CloudFolderPicker';

interface CloudAndRulesSectionProps {
  form: EngineSettings;
  setForm: React.Dispatch<React.SetStateAction<EngineSettings | null>>;
  webdavProfiles: WebDavProfile[];
  inTauri: boolean;
  onSaveSettingsDirect: (fresh: EngineSettings) => Promise<void>;
}

export const CloudAndRulesSection: React.FC<CloudAndRulesSectionProps> = ({
  form,
  setForm,
  webdavProfiles,
  inTauri,
  onSaveSettingsDirect,
}) => {
  const [backupPass, setBackupPass] = useState('');
  const [backupMsg, setBackupMsg] = useState<string | null>(null);
  const [backupErr, setBackupErr] = useState<string | null>(null);
  const backupFileRef = useRef<HTMLInputElement | null>(null);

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
      await onSaveSettingsDirect(fresh);
      setForm(fresh);
      setBackupMsg(
        `還原成功！已匯入 ${res.rulesCount} 條分類規則與 ${res.webdavCount} 組 WebDAV 伺服器設定。`,
      );
    } catch (err) {
      setBackupErr(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <>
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
                  onChange={(e) => handleUpdateRule(rule.id, { domainPattern: e.target.value })}
                />
                <input
                  type="text"
                  className="input-control"
                  style={{ padding: '4px 6px', fontSize: '11.5px' }}
                  placeholder="副檔名 (如 iso,img)"
                  value={rule.extPattern}
                  onChange={(e) => handleUpdateRule(rule.id, { extPattern: e.target.value })}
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
                    onChange={(e) => handleUpdateRule(rule.id, { targetDir: e.target.value })}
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
    </>
  );
};
