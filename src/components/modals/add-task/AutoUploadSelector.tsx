import React from 'react';
import { CloudFolderPicker } from '../../common/CloudFolderPicker';
import type { AutoUploadFormState, AutoUploadKind } from './types';

interface AutoUploadSelectorProps {
  state: AutoUploadFormState;
  onChange: (patch: Partial<AutoUploadFormState>) => void;
}

export const AutoUploadSelector: React.FC<AutoUploadSelectorProps> = ({ state, onChange }) => {
  return (
    <div className="panel-box" style={{ padding: '10px 12px', display: 'grid', gap: '8px' }}>
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: '8px',
          flexWrap: 'wrap',
        }}
      >
        <label style={{ fontSize: '12px', fontWeight: 600, margin: 0 }}>
          完成後自動備份至...（保留本機檔案）
        </label>
        <select
          className="select-control"
          style={{ width: 'auto', minWidth: '220px', fontSize: '12.5px' }}
          value={state.kind}
          onChange={(e) => onChange({ kind: e.target.value as AutoUploadKind })}
        >
          <option value="inherit">依全域/路由設定</option>
          <option value="none">此任務不自動備份</option>
          <option value="webdav">WebDAV / Rclone Google Drive</option>
          <option value="gdrive">Google Drive API</option>
          <option value="smb">SMB 網路芳鄰 (\\NAS\...)</option>
        </select>
      </div>

      {state.kind === 'webdav' && (
        <div style={{ display: 'grid', gap: '8px' }}>
          <div className="form-row-2">
            <select
              className="select-control"
              value={state.profileId}
              onChange={(e) => onChange({ profileId: e.target.value })}
            >
              <option value="">-- 選擇 WebDAV / Rclone 設定檔 --</option>
              {state.webdavProfiles.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name} ({p.id})
                </option>
              ))}
            </select>
            <input
              type="text"
              className="input-control mono"
              placeholder="遠端目錄，例如 /FluxGetBackup"
              value={state.remoteDir}
              onChange={(e) => onChange({ remoteDir: e.target.value })}
            />
          </div>
          {state.profileId && (
            <CloudFolderPicker
              targetKey={`webdav:${state.profileId}`}
              value={state.remoteDir}
              onSelect={(p) => onChange({ remoteDir: p })}
            />
          )}
        </div>
      )}

      {state.kind === 'gdrive' && (
        <div style={{ display: 'grid', gap: '8px' }}>
          <input
            type="text"
            className="input-control mono"
            placeholder="Google Drive 資料夾 ID（選填，留空傳至根目錄）"
            value={state.remoteDir}
            onChange={(e) => onChange({ remoteDir: e.target.value })}
          />
          <CloudFolderPicker
            targetKey="gdrive"
            value={state.remoteDir}
            onSelect={(p) => onChange({ remoteDir: p })}
          />
        </div>
      )}

      {state.kind === 'smb' && (
        <div style={{ display: 'grid', gap: '8px' }}>
          <div className="form-row-2">
            <select
              className="select-control"
              value={state.smbProfileId}
              onChange={(e) => onChange({ smbProfileId: e.target.value })}
            >
              <option value="">-- 手動輸入完整路徑 --</option>
              {state.smbProfiles.map((p) => (
                <option key={p.id} value={p.id}>
                  SMB ({p.name}) · {p.path}
                </option>
              ))}
            </select>
            <input
              type="text"
              className="input-control mono"
              placeholder={
                state.smbProfileId
                  ? '選填子資料夾，例如 Movies'
                  : '\\\\192.168.1.10\\Backup 或 Z:\\Backup'
              }
              value={state.smbPath}
              onChange={(e) => onChange({ smbPath: e.target.value })}
            />
          </div>
          {state.smbProfileId && (
            <CloudFolderPicker
              targetKey={`smb:${state.smbProfileId}`}
              value={state.smbPath}
              onSelect={(p) => onChange({ smbPath: p })}
            />
          )}
        </div>
      )}
    </div>
  );
};
