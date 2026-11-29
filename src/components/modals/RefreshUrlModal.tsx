import React, { useEffect, useState } from 'react';
import { Link2, Play, X } from 'lucide-react';
import { useDownloadStore } from '../../stores/useDownloadStore';

export const RefreshUrlModal: React.FC = () => {
  const taskId = useDownloadStore((s) => s.refreshUrlTaskId);
  const tasks = useDownloadStore((s) => s.tasks);
  const close = useDownloadStore((s) => s.closeRefreshUrlModal);
  const updateTaskUrl = useDownloadStore((s) => s.updateTaskUrl);

  const task = tasks.find((t) => t.id === taskId) ?? null;

  const [newUrl, setNewUrl] = useState('');
  const [cookie, setCookie] = useState('');
  const [referer, setReferer] = useState('');
  const [resumeNow, setResumeNow] = useState(true);
  const [err, setErr] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (task) {
      setNewUrl(task.url);
      setCookie(task.headers['Cookie'] ?? task.headers['cookie'] ?? '');
      setReferer(task.headers['Referer'] ?? task.headers['referer'] ?? '');
      setResumeNow(true);
      setErr(null);
    }
  }, [task?.id]);

  if (!taskId || !task) return null;

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setErr(null);
    try {
      const headers: Record<string, string> = {};
      if (cookie.trim()) headers['Cookie'] = cookie.trim();
      if (referer.trim()) headers['Referer'] = referer.trim();
      await updateTaskUrl(
        task.id,
        newUrl.trim(),
        Object.keys(headers).length > 0 ? headers : undefined,
        resumeNow,
      );
      close();
    } catch (error) {
      setErr(error instanceof Error ? error.message : String(error));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="modal-backdrop" onClick={close}>
      <div className="modal-card" style={{ width: 'min(540px, 95vw)' }} onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2 style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <Link2 size={17} /> 更新過期下載連結並續傳
          </h2>
          <button type="button" className="btn btn-icon btn-ghost" onClick={close}>
            <X size={16} />
          </button>
        </div>

        <form onSubmit={(e) => void handleSubmit(e)}>
          <div className="modal-body">
            <div className="alert-banner info">
              <span>
                適用於網盤／CDN 簽章網址過期。更新連結後將完整保留{' '}
                <strong>{task.filename}</strong> 已下載的分段與位元組進度繼續續傳。
              </span>
            </div>

            <div className="form-field">
              <label>新的有效下載網址</label>
              <input
                type="url"
                required
                autoFocus
                className="input-control mono"
                value={newUrl}
                onChange={(e) => setNewUrl(e.target.value)}
              />
            </div>

            <div className="form-row-2">
              <div className="form-field">
                <label>更新 Cookie (選填)</label>
                <input
                  type="text"
                  className="input-control mono"
                  placeholder="留空維持原設定"
                  value={cookie}
                  onChange={(e) => setCookie(e.target.value)}
                />
              </div>
              <div className="form-field">
                <label>更新 Referer (選填)</label>
                <input
                  type="text"
                  className="input-control mono"
                  placeholder="留空維持原設定"
                  value={referer}
                  onChange={(e) => setReferer(e.target.value)}
                />
              </div>
            </div>

            <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer', fontSize: '12.5px' }}>
              <input
                type="checkbox"
                checked={resumeNow}
                onChange={(e) => setResumeNow(e.target.checked)}
              />
              更新後立即從原有斷點恢復下載
            </label>

            {err && <div className="alert-banner danger">{err}</div>}
          </div>

          <div className="modal-footer">
            <button type="button" className="btn" onClick={close} disabled={busy}>
              取消
            </button>
            <button type="submit" className="btn btn-primary" disabled={busy || !newUrl.trim()}>
              <Play size={14} /> {busy ? '更新中...' : '儲存並續傳'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};
