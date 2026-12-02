import React, { useCallback, useEffect, useMemo, useState } from 'react';
import {
  Cloud,
  HardDrive,
  Info,
  Loader2,
  ShieldCheck,
  Upload,
} from 'lucide-react';
import { fluxClient, isTauriRuntime } from '../../../ipc/client';
import type {
  CloudExplorerTarget,
  WebDavUploadProgress,
} from '../../../ipc/types';
import { useDownloadStore } from '../../../stores/useDownloadStore';
import { formatBytes, formatSpeed } from '../../../utils/format';
import { LocalUploadPanel } from '../LocalUploadPanel';

export interface CloudUploadTabProps {
  readonly activeTarget: CloudExplorerTarget | null;
  readonly currentPath: string;
  readonly currentLabel: string;
  readonly isActiveTab: boolean;
  readonly onUploaded: () => Promise<void>;
  readonly onGoAccounts: () => void;
  readonly onNotice: (msg: string) => void;
  readonly onError: (msg: string) => void;
}

export const CloudUploadTab: React.FC<CloudUploadTabProps> = ({
  activeTarget,
  currentPath,
  currentLabel,
  isActiveTab,
  onUploaded,
  onGoAccounts,
  onNotice,
  onError,
}) => {
  const tasks = useDownloadStore((s) => s.tasks);
  const showToast = useDownloadStore((s) => s.showToast);

  const [uploadTaskId, setUploadTaskId] = useState('');
  const [uploading, setUploading] = useState(false);
  const [uploadProgress, setUploadProgress] = useState<WebDavUploadProgress | null>(null);

  const completedTasks = useMemo(
    () => tasks.filter((t) => t.status === 'completed'),
    [tasks],
  );

  const effectiveUploadTaskId = completedTasks.some((t) => t.id === uploadTaskId)
    ? uploadTaskId
    : (completedTasks[0]?.id ?? '');

  const canUpload =
    Boolean(activeTarget) &&
    (activeTarget?.targetKind === 'webdav' || activeTarget?.targetKind === 'gdrive');

  const isRcloneGdrive =
    activeTarget?.targetKind === 'webdav' &&
    activeTarget.profileId.startsWith('rclone-gdrive-');

  useEffect(() => {
    if (!isActiveTab || !uploading || activeTarget?.targetKind !== 'webdav') {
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
  }, [isActiveTab, uploading, activeTarget?.targetKind]);

  const targetDirDisplay = currentLabel || currentPath || '/';

  const handleUploadCompleted = async () => {
    if (!activeTarget || !effectiveUploadTaskId || !canUpload) return;
    setUploading(true);
    onError('');
    try {
      if (activeTarget.targetKind === 'webdav') {
        const targetUrl = await fluxClient.webdavUploadTask(
          activeTarget.profileId,
          effectiveUploadTaskId,
          currentPath || '/',
        );
        const msg = `上傳完成：${targetUrl}`;
        onNotice(msg);
        showToast('已成功將完成檔案上傳至雲端目錄！', 'success');
      } else if (activeTarget.targetKind === 'gdrive') {
        const uploaded = await fluxClient.gdriveUploadTask(
          effectiveUploadTaskId,
          currentPath && currentPath !== 'root' ? currentPath : undefined,
          activeTarget.profileId || undefined,
        );
        const msg = `已上傳至 Google Drive：${uploaded.name}`;
        onNotice(msg);
        showToast(msg, 'success');
      }
      await onUploaded();
    } catch (err) {
      onError(err instanceof Error ? err.message : String(err));
    } finally {
      setUploading(false);
    }
  };

  const handleUploadLocalPaths = useCallback(
    async (paths: string[], concurrency: number, overwrite: boolean) => {
      if (!activeTarget || paths.length === 0 || !canUpload) return;
      setUploading(true);
      onError('');
      try {
        if (activeTarget.targetKind === 'webdav') {
          const res = await fluxClient.webdavUploadPaths(
            activeTarget.profileId,
            currentPath || '/',
            paths,
            concurrency,
            overwrite,
          );
          const summary = `多線程上傳完成：成功 ${res.uploaded} 檔、略過 ${res.skipped} 檔、失敗 ${res.failed} 檔`;
          if (res.failed > 0 && res.errors.length > 0) {
            onError(`${summary}（${res.errors[0]}）`);
          } else {
            onNotice(summary);
            showToast(summary, 'success');
          }
        } else if (activeTarget.targetKind === 'gdrive') {
          const res = await fluxClient.gdriveUploadPaths(
            paths,
            currentPath && currentPath !== 'root' ? currentPath : undefined,
            concurrency,
            overwrite,
            activeTarget.profileId || undefined,
          );
          const summary = `Google Drive 多線程上傳完成：成功 ${res.uploaded} 檔、略過 ${res.skipped} 檔、失敗 ${res.failed} 檔`;
          if (res.failed > 0 && res.errors.length > 0) {
            onError(`${summary}（${res.errors[0]}）`);
          } else {
            onNotice(summary);
            showToast(summary, 'success');
          }
        }
        await onUploaded();
      } catch (err) {
        onError(err instanceof Error ? err.message : String(err));
      } finally {
        setUploading(false);
      }
    },
    [activeTarget, canUpload, currentPath, onError, onNotice, onUploaded, showToast],
  );

  if (!isTauriRuntime()) {
    return (
      <div className="alert-banner warning">
        雲端與本機多線程上傳僅支援於 FluxGet 桌面版 (.exe) 執行。
      </div>
    );
  }

  if (!canUpload || !activeTarget) {
    return (
      <div
        className="panel-box"
        style={{
          padding: '28px 20px',
          alignItems: 'center',
          textAlign: 'center',
          gap: '10px',
        }}
      >
        <Info size={24} style={{ color: 'var(--accent-text)' }} />
        <div style={{ fontSize: '14px', fontWeight: 600 }}>
          請先在左側選擇「WebDAV / NAS」或「Google Drive」掛載空間
        </div>
        <div style={{ fontSize: '12.5px', color: 'var(--text-secondary)', maxWidth: '460px' }}>
          目前選擇的空間類型為「{activeTarget?.label ?? '未選擇'}」，上傳分頁支援直接將已完成任務或本機檔案／資料夾多線程上傳至 WebDAV 與 Google Drive 目前瀏覽的目錄。
        </div>
        <button type="button" className="btn btn-primary" onClick={onGoAccounts}>
          前往新增 / 管理空間與帳號
        </button>
      </div>
    );
  }

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: '12px', minHeight: 0, overflowY: 'auto' }}>
      <div className="alert-banner info" style={{ alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: '8px' }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', minWidth: 0 }}>
          {activeTarget.targetKind === 'gdrive' ? <Cloud size={15} /> : <HardDrive size={15} />}
          <span>
            <strong>目前上傳目標：</strong>
            {activeTarget.label} — <span className="mono">{targetDirDisplay}</span>
          </span>
        </div>
        {(activeTarget.targetKind === 'gdrive' || isRcloneGdrive) && (
          <span className="badge badge-warning" style={{ fontSize: '11px' }}>
            <ShieldCheck size={11} /> 建議 4～8 線程防限流
          </span>
        )}
      </div>

      {/* Completed Task Upload */}
      <div className="panel-box" style={{ display: 'grid', gap: '10px' }}>
        <div style={{ display: 'flex', alignItems: 'center', gap: '7px', fontSize: '13px', fontWeight: 600 }}>
          <Upload size={15} style={{ color: 'var(--status-success)' }} />
          <span>上傳已完成下載任務至此目錄 ({targetDirDisplay})</span>
        </div>

        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: '10px',
            flexWrap: 'wrap',
          }}
        >
          {completedTasks.length > 0 ? (
            <select
              aria-label="選擇要上傳至雲端的已完成任務"
              className="select-control"
              style={{ flex: 1, minWidth: '220px', height: '32px', padding: '0 10px' }}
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
            <span style={{ fontSize: '12.5px', color: 'var(--text-muted)', flex: 1 }}>
              尚無已完成的下載任務可上傳
            </span>
          )}

          <button
            type="button"
            className="btn btn-primary"
            style={{ height: '32px', fontSize: '12.5px' }}
            disabled={!effectiveUploadTaskId || uploading}
            onClick={() => void handleUploadCompleted()}
          >
            {uploading ? <Loader2 size={13} /> : <Upload size={13} />}
            {uploading ? '串流上傳中...' : '上傳至此資料夾'}
          </button>
        </div>

        {uploading && activeTarget.targetKind === 'webdav' && (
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
      </div>

      {/* Local File / Folder Drag & Multi-threaded Upload */}
      <div className="panel-box">
        <LocalUploadPanel
          open={isActiveTab && canUpload}
          targetLabel={`${activeTarget.label} (${targetDirDisplay})`}
          uploading={uploading}
          defaultConcurrency={activeTarget.targetKind === 'gdrive' || isRcloneGdrive ? 4 : 6}
          onUploadPaths={handleUploadLocalPaths}
        />
      </div>
    </div>
  );
};
