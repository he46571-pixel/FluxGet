import React from 'react';
import { FolderOpen, Loader2, MonitorCheck, RefreshCw, ShieldAlert, Sparkles, Zap } from 'lucide-react';
import { fluxClient, getLabStreamUrl } from '../../../ipc/client';
import type {
  AddTaskRequest,
  DownloadTask,
  EngineSettings,
  MediaToolsStatus,
  PlatformInfo,
} from '../../../ipc/types';

interface MediaToolsSectionProps {
  form: EngineSettings;
  setForm: React.Dispatch<React.SetStateAction<EngineSettings | null>>;
  inTauri: boolean;
  mediaTools: MediaToolsStatus | null;
  installingMediaTools: boolean;
  toolErr: string | null;
  onInstallTools: () => Promise<void>;
  platform: PlatformInfo | null;
  onAddLabTask: (req: AddTaskRequest) => Promise<DownloadTask>;
  onCloseModal: () => void;
}

export const MediaToolsSection: React.FC<MediaToolsSectionProps> = ({
  form,
  setForm,
  inTauri,
  mediaTools,
  installingMediaTools,
  toolErr,
  onInstallTools,
  platform,
  onAddLabTask,
  onCloseModal,
}) => {
  return (
    <>
      <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '8px' }}>
        <div className="panel-box-header">
          <span>YouTube / 各大影音平台解析核心 (`yt-dlp` + `ffmpeg`)</span>
          <button
            type="button"
            className="btn btn-primary"
            style={{ height: '26px', fontSize: '11.5px' }}
            disabled={installingMediaTools}
            onClick={() => void onInstallTools()}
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
              void onAddLabTask({
                url: getLabStreamUrl('128mb-turbo'),
                maxConnections: 16,
                forceMaxConnections: true,
                startImmediately: true,
              });
              onCloseModal();
            }}
          >
            <Zap size={12} /> 128 MB (16 線程動態切分)
          </button>
          <button
            type="button"
            className="btn"
            style={{ height: '28px', fontSize: '11.5px' }}
            onClick={() => {
              void onAddLabTask({
                url: getLabStreamUrl('256mb-extreme'),
                maxConnections: 32,
                forceMaxConnections: true,
                startImmediately: true,
              });
              onCloseModal();
            }}
          >
            <Sparkles size={12} /> 256 MB (32 線程極速)
          </button>
          <button
            type="button"
            className="btn"
            style={{ height: '28px', fontSize: '11.5px' }}
            onClick={() => {
              void onAddLabTask({
                url: getLabStreamUrl('48mb-antiban'),
                maxConnections: 24,
                forceMaxConnections: true,
                startImmediately: true,
              });
              onCloseModal();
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
    </>
  );
};
