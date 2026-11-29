import React, { useState } from 'react';
import { AlertTriangle, Trash2, X } from 'lucide-react';
import { useDownloadStore } from '../../stores/useDownloadStore';

export const DeleteConfirmModal: React.FC = () => {
  const ids = useDownloadStore((s) => s.deleteConfirmTaskIds);
  const tasks = useDownloadStore((s) => s.tasks);
  const closeDeleteConfirm = useDownloadStore((s) => s.closeDeleteConfirm);
  const deleteTask = useDownloadStore((s) => s.deleteTask);
  const batchDelete = useDownloadStore((s) => s.batchDelete);

  const [deleteFiles, setDeleteFiles] = useState(false);
  const [busy, setBusy] = useState(false);

  if (!ids || ids.length === 0) return null;

  const firstTask = tasks.find((t) => t.id === ids[0]);
  const isSingle = ids.length === 1;

  const handleConfirm = async () => {
    setBusy(true);
    try {
      if (isSingle) {
        await deleteTask(ids[0], deleteFiles);
      } else {
        await batchDelete(ids, deleteFiles);
      }
      setDeleteFiles(false);
      closeDeleteConfirm();
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={closeDeleteConfirm}>
      <div className="modal-card" style={{ width: 'min(460px, 95vw)' }} onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2 style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <AlertTriangle size={17} style={{ color: 'var(--status-danger)' }} />
            確認移除下載任務
          </h2>
          <button type="button" className="btn btn-icon btn-ghost" onClick={closeDeleteConfirm}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body" style={{ fontSize: '13px' }}>
          <p style={{ margin: 0, color: 'var(--text-secondary)' }}>
            {isSingle
              ? `確定要移除任務「${firstTask?.filename ?? ids[0]}」嗎？`
              : `確定要移除已勾選的 ${ids.length} 個下載任務嗎？`}
          </p>

          <label
            style={{
              display: 'flex',
              alignItems: 'center',
              gap: '8px',
              padding: '10px 12px',
              borderRadius: '8px',
              background: 'var(--bg-sidebar)',
              border: '1px solid var(--border-subtle)',
              cursor: 'pointer',
            }}
          >
            <input
              type="checkbox"
              checked={deleteFiles}
              onChange={(e) => setDeleteFiles(e.target.checked)}
            />
            <span>同時刪除磁碟上的實體檔案（含 `.fluxpart` 暫存檔）</span>
          </label>
        </div>

        <div className="modal-footer">
          <button type="button" className="btn" onClick={closeDeleteConfirm} disabled={busy}>
            取消
          </button>
          <button
            type="button"
            className="btn btn-danger-soft"
            style={{ fontWeight: 600 }}
            onClick={() => void handleConfirm()}
            disabled={busy}
          >
            <Trash2 size={14} /> {busy ? '處理中...' : '確認移除'}
          </button>
        </div>
      </div>
    </div>
  );
};
