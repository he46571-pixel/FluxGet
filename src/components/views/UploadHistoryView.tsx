import React from 'react';
import {
  AlertCircle,
  CheckCircle2,
  CloudUpload,
  Loader2,
  RefreshCw,
  Trash2,
} from 'lucide-react';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { formatBytes, formatSpeed } from '../../utils/format';

function formatTime(ms: number): string {
  if (!ms) return '—';
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(d.getMonth() + 1)}/${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

export const UploadHistoryView: React.FC = () => {
  const uploadRecords = useDownloadStore((s) => s.uploadRecords);
  const uploadProgress = useDownloadStore((s) => s.uploadProgress);
  const searchQuery = useDownloadStore((s) => s.searchQuery);
  const retryUploadRecord = useDownloadStore((s) => s.retryUploadRecord);
  const deleteUploadRecord = useDownloadStore((s) => s.deleteUploadRecord);
  const clearFinishedUploadRecords = useDownloadStore((s) => s.clearFinishedUploadRecords);

  const q = searchQuery.trim().toLowerCase();
  const filtered = q
    ? uploadRecords.filter(
        (r) =>
          r.filename.toLowerCase().includes(q) ||
          r.targetLabel.toLowerCase().includes(q) ||
          r.remoteDir.toLowerCase().includes(q),
      )
    : uploadRecords;

  const hasFinished = uploadRecords.some((r) => r.status !== 'uploading');

  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: '10px', padding: '4px 2px' }}>
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: '10px',
          flexWrap: 'wrap',
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
          <CloudUpload size={16} style={{ color: 'var(--accent-text)' }} />
          <strong style={{ fontSize: '13.5px' }}>雲端上傳紀錄（手動上傳 &amp; 自動備份）</strong>
          <span className="pill-badge num-tabular">{filtered.length} 筆</span>
        </div>
        {hasFinished && (
          <button
            type="button"
            className="btn-secondary"
            style={{ fontSize: '12px', padding: '5px 10px' }}
            onClick={() => void clearFinishedUploadRecords()}
          >
            <Trash2 size={13} /> 清除已完成/失敗紀錄
          </button>
        )}
      </div>

      {uploadProgress?.uploading && (
        <div
          className="panel-box"
          style={{
            padding: '10px 14px',
            borderColor: 'var(--accent-color)',
            display: 'grid',
            gap: '6px',
          }}
        >
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '8px' }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: '6px', minWidth: 0 }}>
              <Loader2 size={14} className="spin" style={{ color: 'var(--accent-text)', flexShrink: 0 }} />
              <strong
                style={{
                  fontSize: '12.5px',
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  whiteSpace: 'nowrap',
                }}
              >
                正在上傳：{uploadProgress.filename || '準備中...'}
              </strong>
            </div>
            <span className="mono num-tabular" style={{ fontSize: '12px', color: 'var(--accent-text)' }}>
              {uploadProgress.percent.toFixed(1)}% · ↑ {formatSpeed(uploadProgress.speedBps)}
            </span>
          </div>
          <div className="progress-track" style={{ height: '6px' }}>
            <div
              className="progress-fill"
              style={{
                width: `${Math.min(100, Math.max(2, uploadProgress.percent))}%`,
              }}
            />
          </div>
          <div className="muted num-tabular" style={{ fontSize: '11.5px', display: 'flex', gap: '12px' }}>
            <span>
              已傳 {formatBytes(uploadProgress.uploadedBytes)} / {formatBytes(uploadProgress.totalBytes)}
            </span>
            {(uploadProgress.totalFiles ?? 0) > 0 && (
              <span>
                檔案進度 {uploadProgress.completedFiles ?? 0} / {uploadProgress.totalFiles}
              </span>
            )}
            {(uploadProgress.activeThreads ?? 0) > 0 && <span>併發 {uploadProgress.activeThreads} 線程</span>}
          </div>
        </div>
      )}

      {filtered.length === 0 ? (
        <div
          className="panel-box"
          style={{
            padding: '36px 20px',
            textAlign: 'center',
            color: 'var(--text-secondary)',
            fontSize: '13px',
          }}
        >
          尚無雲端上傳紀錄。您可於上方「Google Drive」、「WebDAV / NAS」上傳檔案或資料夾，或於下載任務設定自動備份。
        </div>
      ) : (
        <div style={{ display: 'flex', flexDirection: 'column', gap: '8px' }}>
          {filtered.map((rec) => {
            const isUploading = rec.status === 'uploading';
            const isDone = rec.status === 'completed';
            return (
              <div
                key={rec.id}
                className="panel-box"
                style={{
                  padding: '10px 14px',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: '12px',
                }}
              >
                <div style={{ minWidth: 0, flex: 1, display: 'grid', gap: '4px' }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
                    {isUploading ? (
                      <Loader2 size={14} className="spin" style={{ color: 'var(--accent-text)', flexShrink: 0 }} />
                    ) : isDone ? (
                      <CheckCircle2 size={14} style={{ color: 'var(--status-success)', flexShrink: 0 }} />
                    ) : (
                      <AlertCircle size={14} style={{ color: 'var(--status-danger)', flexShrink: 0 }} />
                    )}
                    <strong
                      style={{
                        fontSize: '13px',
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                        whiteSpace: 'nowrap',
                        maxWidth: '420px',
                      }}
                      title={rec.filename}
                    >
                      {rec.filename}
                    </strong>
                    <span className="pill-badge" style={{ fontSize: '10.5px' }}>
                      {rec.sourceKind === 'auto' ? '自動備份' : '手動上傳'}
                    </span>
                    <span
                      className="pill-badge"
                      style={{
                        fontSize: '10.5px',
                        color: isDone
                          ? 'var(--status-success)'
                          : isUploading
                            ? 'var(--accent-text)'
                            : 'var(--status-danger)',
                      }}
                    >
                      {isDone ? '已完成' : isUploading ? '上傳中' : '失敗'}
                    </span>
                  </div>

                  <div
                    className="muted num-tabular"
                    style={{ fontSize: '11.5px', display: 'flex', gap: '10px', flexWrap: 'wrap' }}
                  >
                    <span>目標：{rec.targetLabel}</span>
                    <span className="mono">路徑：{rec.remoteDir || '/'}</span>
                    <span>大小：{formatBytes(rec.totalBytes)}</span>
                    <span>時間：{formatTime(rec.completedAtMs ?? rec.createdAtMs)}</span>
                  </div>

                  {rec.errorMessage && (
                    <div style={{ fontSize: '11.5px', color: 'var(--status-danger)' }}>{rec.errorMessage}</div>
                  )}
                </div>

                <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexShrink: 0 }}>
                  {!isUploading && rec.localPath && (
                    <button
                      type="button"
                      className="icon-btn"
                      title="重新上傳"
                      onClick={() => void retryUploadRecord(rec.id)}
                    >
                      <RefreshCw size={14} />
                    </button>
                  )}
                  {!isUploading && (
                    <button
                      type="button"
                      className="icon-btn danger"
                      title="刪除此筆紀錄"
                      onClick={() => void deleteUploadRecord(rec.id)}
                    >
                      <Trash2 size={14} />
                    </button>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
};
