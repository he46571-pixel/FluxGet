import React, { useEffect, useState } from 'react';
import { ArrowDownToLine, ExternalLink, Loader2, RefreshCw, ShieldCheck } from 'lucide-react';
import { fluxClient } from '../../../ipc/client';
import type { AppUpdateInfo, EngineSettings, UpdateChannel } from '../../../ipc/types';
import { useDownloadStore } from '../../../stores/useDownloadStore';
import { formatBytes, formatSpeed } from '../../../utils/format';

interface UpdaterSectionProps {
  form: EngineSettings;
  setForm: React.Dispatch<React.SetStateAction<EngineSettings | null>>;
  inTauri: boolean;
}

const STAGE_LABEL: Record<string, string> = {
  idle: '待命中',
  downloading: '64 線程高速下載更新檔中...',
  verifying: '正在比對 SHA-256 數位指紋...',
  staging: '正在解壓並準備原子切換更新檔...',
  applying: '正在套用更新並準備重啟 FluxGet...',
  error: '更新過程發生錯誤',
};

export const UpdaterSection: React.FC<UpdaterSectionProps> = ({ form, setForm, inTauri }) => {
  const updateProgress = useDownloadStore((s) => s.updateProgress);
  const setUpdateProgress = useDownloadStore((s) => s.setUpdateProgress);

  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateInfo, setUpdateInfo] = useState<AppUpdateInfo | null>(null);
  const [updateErr, setUpdateErr] = useState<string | null>(null);
  const [applying, setApplying] = useState(false);
  const [applyMessage, setApplyMessage] = useState<string | null>(null);

  const channel: UpdateChannel = form.updateChannel === 'beta' ? 'beta' : 'stable';

  useEffect(() => {
    if (!inTauri || !applying) return;
    let alive = true;
    const timer = window.setInterval(() => {
      void fluxClient
        .getUpdateProgress()
        .then((snap) => {
          if (alive) setUpdateProgress(snap);
        })
        .catch(() => {});
    }, 300);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, [inTauri, applying, setUpdateProgress]);

  if (!inTauri) return null;

  const handleCheckUpdate = async () => {
    setCheckingUpdate(true);
    setUpdateErr(null);
    setApplyMessage(null);
    try {
      const info = await fluxClient.checkAppUpdate(undefined, channel);
      setUpdateInfo(info);
    } catch (err) {
      setUpdateErr(err instanceof Error ? err.message : String(err));
    } finally {
      setCheckingUpdate(false);
    }
  };

  const handleDownloadAndApply = async () => {
    if (!updateInfo?.assetUrl) return;
    setApplying(true);
    setUpdateErr(null);
    setApplyMessage(null);
    try {
      const res = await fluxClient.downloadAndApplyUpdate({
        assetUrl: updateInfo.assetUrl,
        expectedSha256: updateInfo.expectedSha256 ?? undefined,
        assetName: updateInfo.assetName ?? undefined,
        channel,
      });
      setApplyMessage(res.message);
    } catch (err) {
      setUpdateErr(err instanceof Error ? err.message : String(err));
    } finally {
      setApplying(false);
    }
  };

  const isBusy = applying || Boolean(updateProgress?.active);

  return (
    <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '8px' }}>
      <div className="panel-box-header" style={{ flexWrap: 'wrap', gap: '8px' }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
          <span>版本資訊與雙軌智慧更新 (目前版本 v{updateInfo?.currentVersion ?? '0.8.0'})</span>
          {updateInfo?.installMode && (
            <span className="badge badge-accent">
              {updateInfo.installMode === 'portable' ? '可攜版 (Portable ZIP)' : '安裝版 (Installer)'}
            </span>
          )}
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
          <select
            aria-label="更新通道"
            className="select-control"
            style={{ width: 'auto', minHeight: '26px', height: '26px', padding: '0 8px', fontSize: '11.5px' }}
            value={channel}
            onChange={(e) =>
              setForm({ ...form, updateChannel: e.target.value as UpdateChannel })
            }
          >
            <option value="stable">正式版通道 (Stable)</option>
            <option value="beta">搶先體驗通道 (Beta)</option>
          </select>

          <button
            type="button"
            className="btn"
            style={{ height: '26px', fontSize: '11.5px' }}
            disabled={checkingUpdate || isBusy}
            onClick={() => void handleCheckUpdate()}
          >
            {checkingUpdate ? <Loader2 size={12} /> : <RefreshCw size={12} />}
            {checkingUpdate ? '檢查中...' : '檢查最新版本'}
          </button>
        </div>
      </div>

      {updateErr && <div className="alert-banner danger">{updateErr}</div>}
      {applyMessage && <div className="alert-banner info">{applyMessage}</div>}

      {updateInfo && (
        <div style={{ display: 'grid', gap: '8px' }}>
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
            <span style={{ color: updateInfo.hasUpdate ? 'var(--accent-text)' : 'var(--status-success)', fontWeight: 600 }}>
              {updateInfo.hasUpdate
                ? `發現新版本 v${updateInfo.latestVersion} (${updateInfo.channel ?? channel})`
                : `目前已是最新版本 (v${updateInfo.currentVersion})`}
            </span>
            {updateInfo.publishedAt && (
              <span style={{ color: 'var(--text-muted)', fontSize: '11px' }}>
                發布時間：{new Date(updateInfo.publishedAt).toLocaleDateString()}
              </span>
            )}
          </div>

          {updateInfo.hasUpdate && (
            <>
              {(updateInfo.assetName || updateInfo.expectedSha256) && (
                <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap', color: 'var(--text-secondary)', fontSize: '11.5px' }}>
                  {updateInfo.assetName && (
                    <span className="mono">
                      更新包：{updateInfo.assetName}
                      {updateInfo.assetSize ? ` (${formatBytes(updateInfo.assetSize)})` : ''}
                    </span>
                  )}
                  {updateInfo.expectedSha256 && (
                    <span className="badge badge-success" title={updateInfo.expectedSha256}>
                      <ShieldCheck size={10} /> SHA-256 校驗就緒
                    </span>
                  )}
                </div>
              )}

              {updateInfo.notes && (
                <div
                  style={{
                    maxHeight: '130px',
                    overflowY: 'auto',
                    padding: '8px 10px',
                    borderRadius: '6px',
                    background: 'var(--bg-sidebar)',
                    border: '1px solid var(--border-subtle)',
                    whiteSpace: 'pre-wrap',
                    fontSize: '11.5px',
                    color: 'var(--text-secondary)',
                    lineHeight: 1.5,
                  }}
                >
                  {updateInfo.notes}
                </div>
              )}

              {(isBusy || (updateProgress && updateProgress.stage !== 'idle')) && updateProgress && (
                <div style={{ display: 'grid', gap: '4px' }}>
                  <div className="num-tabular" style={{ display: 'flex', justifyContent: 'space-between', fontSize: '11.5px', color: 'var(--text-secondary)' }}>
                    <span>{STAGE_LABEL[updateProgress.stage] ?? updateProgress.stage}</span>
                    <span>
                      {updateProgress.totalBytes > 0
                        ? `${formatBytes(updateProgress.downloadedBytes)} / ${formatBytes(updateProgress.totalBytes)} (${updateProgress.percent.toFixed(1)}%) · ${formatSpeed(updateProgress.speedBps)}`
                        : `${updateProgress.percent.toFixed(0)}%`}
                    </span>
                  </div>
                  <div className="progress-track" style={{ height: '6px' }}>
                    <div
                      className={`progress-fill ${updateProgress.stage === 'error' ? 'error' : ''}`}
                      style={{
                        width: `${Math.max(4, Math.min(100, updateProgress.percent))}%`,
                      }}
                    />
                  </div>
                  {updateProgress.error && (
                    <div style={{ color: 'var(--status-danger)', fontSize: '11.5px' }}>
                      {updateProgress.error}
                    </div>
                  )}
                </div>
              )}

              <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
                {updateInfo.assetUrl && (
                  <button
                    type="button"
                    className="btn btn-primary"
                    style={{ height: '29px', fontSize: '12px' }}
                    disabled={isBusy}
                    onClick={() => void handleDownloadAndApply()}
                  >
                    {isBusy ? <Loader2 size={13} /> : <ArrowDownToLine size={13} />}
                    {isBusy ? '更新處理中...' : '一鍵下載並自動套用更新 (重啟生效)'}
                  </button>
                )}
                {updateInfo.releaseUrl && (
                  <a
                    href={updateInfo.releaseUrl}
                    target="_blank"
                    rel="noreferrer"
                    className="btn"
                    style={{ height: '29px', fontSize: '12px', textDecoration: 'none' }}
                  >
                    <ExternalLink size={12} /> 前往 Release 頁面
                  </a>
                )}
              </div>
            </>
          )}
        </div>
      )}
    </div>
  );
};
