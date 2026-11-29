import React, { useEffect, useState } from 'react';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { FilePlus2, FolderUp, Loader2, Upload, Zap } from 'lucide-react';
import { fluxClient, isTauriRuntime } from '../../ipc/client';
import type { WebDavUploadProgress } from '../../ipc/types';
import { formatBytes, formatSpeed } from '../../utils/format';

interface LocalUploadPanelProps {
  open: boolean;
  targetLabel: string;
  uploading: boolean;
  defaultConcurrency?: number;
  disabled?: boolean;
  onUploadPaths: (paths: string[], concurrency: number, overwrite: boolean) => Promise<void>;
}

export const LocalUploadPanel: React.FC<LocalUploadPanelProps> = ({
  open,
  targetLabel,
  uploading,
  defaultConcurrency = 6,
  disabled = false,
  onUploadPaths,
}) => {
  const [concurrency, setConcurrency] = useState<number>(defaultConcurrency);
  const [overwrite, setOverwrite] = useState<boolean>(false);
  const [draggingOver, setDraggingOver] = useState<boolean>(false);
  const [progress, setProgress] = useState<WebDavUploadProgress | null>(null);

  useEffect(() => {
    setConcurrency(defaultConcurrency);
  }, [defaultConcurrency]);

  useEffect(() => {
    if (!open || !uploading) {
      setProgress(null);
      return;
    }
    let cancelled = false;
    const poll = () => {
      void fluxClient
        .getWebdavUploadProgress()
        .then((p) => {
          if (!cancelled) setProgress(p);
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

  useEffect(() => {
    if (!open || !isTauriRuntime() || disabled) {
      setDraggingOver(false);
      return;
    }
    let unlisten: (() => void) | null = null;
    let active = true;

    void getCurrentWebview()
      .onDragDropEvent((event) => {
        if (!active) return;
        const kind = event.payload.type;
        if (kind === 'enter' || kind === 'over') {
          setDraggingOver(true);
        } else if (kind === 'leave') {
          setDraggingOver(false);
        } else if (kind === 'drop') {
          setDraggingOver(false);
          const dropped = event.payload.paths ?? [];
          if (dropped.length > 0 && !uploading) {
            void onUploadPaths(dropped, concurrency, overwrite);
          }
        }
      })
      .then((fn) => {
        if (!active) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {});

    return () => {
      active = false;
      if (unlisten) unlisten();
    };
  }, [open, disabled, uploading, concurrency, overwrite, onUploadPaths]);

  const handlePickFiles = async () => {
    const picked = await fluxClient.pickFiles(true);
    if (picked.length > 0) {
      await onUploadPaths(picked, concurrency, overwrite);
    }
  };

  const handlePickFolder = async () => {
    const folder = await fluxClient.pickFolder();
    if (folder) {
      await onUploadPaths([folder], concurrency, overwrite);
    }
  };

  const busy = uploading || disabled;

  return (
    <div
      style={{
        display: 'grid',
        gap: '8px',
        padding: '10px 12px',
        borderRadius: '8px',
        border: draggingOver
          ? '1.5px dashed var(--accent-primary)'
          : '1px dashed var(--border-strong)',
        background: draggingOver ? 'var(--accent-soft)' : 'var(--bg-canvas)',
        transition: 'border-color 0.15s ease, background 0.15s ease',
      }}
    >
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: '8px',
          flexWrap: 'wrap',
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: '6px', fontSize: '12px', fontWeight: 600 }}>
          <Zap size={13} style={{ color: '#0ea5e9' }} />
          <span>電腦檔案 / 資料夾多線程快速上傳至 {targetLabel}</span>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
          <label
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: '4px',
              fontSize: '11.5px',
              color: 'var(--text-secondary)',
              margin: 0,
            }}
          >
            線程
            <select
              className="select-control"
              style={{ width: 'auto', minHeight: '28px', padding: '2px 8px', fontSize: '11.5px' }}
              value={concurrency}
              disabled={busy}
              onChange={(e) => setConcurrency(Number(e.target.value))}
            >
              <option value={1}>1 線程</option>
              <option value={4}>4 線程</option>
              <option value={6}>6 線程 (推薦)</option>
              <option value={8}>8 線程</option>
              <option value={12}>12 線程</option>
            </select>
          </label>

          <label
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: '5px',
              fontSize: '11.5px',
              color: 'var(--text-secondary)',
              cursor: 'pointer',
              margin: 0,
            }}
          >
            <input
              type="checkbox"
              checked={overwrite}
              disabled={busy}
              onChange={(e) => setOverwrite(e.target.checked)}
            />
            覆蓋同名檔案
          </label>

          <button
            type="button"
            className="btn"
            style={{ height: '30px', fontSize: '12px' }}
            disabled={busy || !isTauriRuntime()}
            onClick={() => void handlePickFiles()}
          >
            {uploading ? <Loader2 size={13} /> : <FilePlus2 size={13} />}
            選擇本機檔案 (可多選)
          </button>

          <button
            type="button"
            className="btn btn-primary"
            style={{ height: '30px', fontSize: '12px' }}
            disabled={busy || !isTauriRuntime()}
            onClick={() => void handlePickFolder()}
          >
            {uploading ? <Loader2 size={13} /> : <FolderUp size={13} />}
            選擇資料夾整包上傳
          </button>
        </div>
      </div>

      <div style={{ fontSize: '11.5px', color: 'var(--text-muted)', display: 'flex', alignItems: 'center', gap: '6px' }}>
        <Upload size={12} />
        <span>
          提示：可直接將 Windows 檔案總管中的檔案或整個資料夾拖曳至此視窗放開，自動遞迴建立遠端子目錄並以 {concurrency} 線程並發極速上傳。
        </span>
      </div>

      {uploading && (
        <div style={{ display: 'grid', gap: '4px', marginTop: '2px' }}>
          <div
            className="num-tabular"
            style={{
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'space-between',
              gap: '8px',
              fontSize: '11.5px',
              color: 'var(--text-secondary)',
            }}
          >
            <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
              正在上傳：{progress?.filename || '掃描本機檔案清單中...'}
              {progress && progress.totalFiles && progress.totalFiles > 0
                ? ` (${progress.completedFiles ?? 0}/${progress.totalFiles} 檔${progress.skippedFiles ? `, 略過 ${progress.skippedFiles}` : ''} · ${progress.activeThreads ?? concurrency} 線程)`
                : ''}
            </span>
            <span style={{ flexShrink: 0 }}>
              {progress && progress.totalBytes > 0
                ? `${formatBytes(progress.uploadedBytes)} / ${formatBytes(progress.totalBytes)} (${progress.percent.toFixed(1)}%) · ↑ ${formatSpeed(progress.speedBps)}`
                : '並發串流中...'}
            </span>
          </div>
          <div className="progress-track" style={{ height: '6px' }}>
            <div
              className="progress-fill completed"
              style={{
                width: `${Math.max(4, Math.min(100, progress?.percent ?? 8))}%`,
              }}
            />
          </div>
        </div>
      )}
    </div>
  );
};
