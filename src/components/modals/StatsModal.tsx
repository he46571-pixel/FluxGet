import React, { useMemo, useRef, useState } from 'react';
import { BarChart3, Download, FileDown, FileUp, Globe, HardDrive, X } from 'lucide-react';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { categoryLabel, formatBytes } from '../../utils/format';

interface StatsModalProps {
  open: boolean;
  onClose: () => void;
}

export const StatsModal: React.FC<StatsModalProps> = ({ open, onClose }) => {
  const tasks = useDownloadStore((s) => s.tasks);
  const batchAddTasks = useDownloadStore((s) => s.batchAddTasks);
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const [importMsg, setImportMsg] = useState<string | null>(null);
  const [importErr, setImportErr] = useState<string | null>(null);

  const stats = useMemo(() => {
    const now = Date.now();
    const startOfToday = new Date();
    startOfToday.setHours(0, 0, 0, 0);
    const todayMs = startOfToday.getTime();
    const weekMs = now - 7 * 24 * 60 * 60 * 1000;

    let totalBytes = 0;
    let todayBytes = 0;
    let weekBytes = 0;
    let completedCount = 0;
    let errorCount = 0;

    const domainMap = new Map<string, { bytes: number; count: number }>();
    const catMap = new Map<string, number>();

    for (const t of tasks) {
      totalBytes += t.downloadedBytes;
      if (t.createdAtMs >= todayMs || (t.completedAtMs && t.completedAtMs >= todayMs)) {
        todayBytes += t.downloadedBytes;
      }
      if (t.createdAtMs >= weekMs || (t.completedAtMs && t.completedAtMs >= weekMs)) {
        weekBytes += t.downloadedBytes;
      }
      if (t.status === 'completed') completedCount++;
      if (t.status === 'error') errorCount++;

      const dom = t.domain || 'unknown';
      const curDom = domainMap.get(dom) ?? { bytes: 0, count: 0 };
      curDom.bytes += t.downloadedBytes;
      curDom.count += 1;
      domainMap.set(dom, curDom);

      catMap.set(t.category, (catMap.get(t.category) ?? 0) + t.downloadedBytes);
    }

    const topDomains = Array.from(domainMap.entries())
      .map(([domain, info]) => ({ domain, ...info }))
      .sort((a, b) => b.bytes - a.bytes)
      .slice(0, 6);

    const topCategories = Array.from(catMap.entries())
      .map(([category, bytes]) => ({ category, bytes }))
      .sort((a, b) => b.bytes - a.bytes);

    return {
      totalBytes,
      todayBytes,
      weekBytes,
      completedCount,
      errorCount,
      topDomains,
      topCategories,
    };
  }, [tasks]);

  if (!open) return null;

  const exportTxt = () => {
    const lines = tasks.map((t) => t.url).filter(Boolean);
    const blob = new Blob([lines.join('\n')], { type: 'text/plain;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `fluxget-urls-${new Date().toISOString().slice(0, 10)}.txt`;
    a.click();
    URL.revokeObjectURL(url);
  };

  const exportJson = () => {
    const payload = tasks.map((t) => ({
      url: t.url,
      filename: t.filename,
      category: t.category,
      saveDir: t.saveDir,
      totalBytes: t.totalBytes,
      status: t.status,
    }));
    const blob = new Blob([JSON.stringify(payload, null, 2)], {
      type: 'application/json;charset=utf-8',
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `fluxget-tasks-${new Date().toISOString().slice(0, 10)}.json`;
    a.click();
    URL.revokeObjectURL(url);
  };

  const handleImportFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = '';
    if (!file) return;
    setImportMsg(null);
    setImportErr(null);

    try {
      const text = await file.text();
      let urls: string[] = [];
      if (file.name.toLowerCase().endsWith('.json')) {
        const parsed = JSON.parse(text) as Array<{ url?: string }>;
        if (Array.isArray(parsed)) {
          urls = parsed
            .map((x) => (typeof x?.url === 'string' ? x.url.trim() : ''))
            .filter((u) => u.startsWith('http://') || u.startsWith('https://'));
        }
      } else {
        urls = text
          .split(/\r?\n/)
          .map((l) => l.trim())
          .filter((l) => l.startsWith('http://') || l.startsWith('https://'));
      }
      const unique = Array.from(new Set(urls));
      if (unique.length === 0) {
        setImportErr('檔案內未找到有效的 http:// 或 https:// 下載網址');
        return;
      }
      await batchAddTasks(
        unique.map((u) => ({
          url: u,
          startImmediately: true,
        })),
      );
      setImportMsg(`已成功匯入並建立 ${unique.length} 個下載任務！`);
    } catch (err) {
      setImportErr(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(720px, 96vw)' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <BarChart3 size={18} style={{ color: 'var(--accent-primary)' }} />
            <h2>歷史頻寬統計儀表板 &amp; 清單匯入匯出</h2>
          </div>
          <button type="button" className="btn btn-icon btn-ghost" onClick={onClose}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body">
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(4, 1fr)', gap: '10px' }}>
            <div className="panel-box">
              <div style={{ fontSize: '11px', color: 'var(--text-muted)' }}>今日下載流量</div>
              <div className="num-tabular" style={{ fontSize: '17px', fontWeight: 700, color: 'var(--accent-text)', marginTop: '4px' }}>
                {formatBytes(stats.todayBytes)}
              </div>
            </div>
            <div className="panel-box">
              <div style={{ fontSize: '11px', color: 'var(--text-muted)' }}>近 7 日總流量</div>
              <div className="num-tabular" style={{ fontSize: '17px', fontWeight: 700, marginTop: '4px' }}>
                {formatBytes(stats.weekBytes)}
              </div>
            </div>
            <div className="panel-box">
              <div style={{ fontSize: '11px', color: 'var(--text-muted)' }}>歷史累計下載</div>
              <div className="num-tabular" style={{ fontSize: '17px', fontWeight: 700, color: 'var(--status-success)', marginTop: '4px' }}>
                {formatBytes(stats.totalBytes)}
              </div>
            </div>
            <div className="panel-box">
              <div style={{ fontSize: '11px', color: 'var(--text-muted)' }}>任務完成 / 總數</div>
              <div className="num-tabular" style={{ fontSize: '17px', fontWeight: 700, marginTop: '4px' }}>
                {stats.completedCount} / {tasks.length}
              </div>
            </div>
          </div>

          <div className="form-row-2">
            <div className="panel-box">
              <div className="panel-box-header">
                <span style={{ display: 'inline-flex', alignItems: 'center', gap: '6px' }}>
                  <Globe size={14} /> 來源網域流量排行
                </span>
              </div>
              {stats.topDomains.length === 0 ? (
                <div style={{ fontSize: '12px', color: 'var(--text-muted)' }}>尚無下載紀錄</div>
              ) : (
                <div style={{ display: 'grid', gap: '6px', fontSize: '12px' }}>
                  {stats.topDomains.map((d) => (
                    <div key={d.domain} style={{ display: 'flex', justifyContent: 'space-between', gap: '8px' }}>
                      <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                        {d.domain} ({d.count})
                      </span>
                      <strong className="num-tabular">{formatBytes(d.bytes)}</strong>
                    </div>
                  ))}
                </div>
              )}
            </div>

            <div className="panel-box">
              <div className="panel-box-header">
                <span style={{ display: 'inline-flex', alignItems: 'center', gap: '6px' }}>
                  <HardDrive size={14} /> 檔案類型容量佔比
                </span>
              </div>
              {stats.topCategories.length === 0 ? (
                <div style={{ fontSize: '12px', color: 'var(--text-muted)' }}>尚無下載紀錄</div>
              ) : (
                <div style={{ display: 'grid', gap: '6px', fontSize: '12px' }}>
                  {stats.topCategories.map((c) => (
                    <div key={c.category} style={{ display: 'flex', justifyContent: 'space-between', gap: '8px' }}>
                      <span>{categoryLabel(c.category as never)}</span>
                      <strong className="num-tabular">{formatBytes(c.bytes)}</strong>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </div>

          <div className="panel-box">
            <div className="panel-box-header">
              <span>下載清單匯入 / 匯出 (.txt / .json)</span>
            </div>
            <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap' }}>
              <button type="button" className="btn" onClick={exportTxt} disabled={tasks.length === 0}>
                <FileDown size={14} /> 匯出網址清單 (.txt)
              </button>
              <button type="button" className="btn" onClick={exportJson} disabled={tasks.length === 0}>
                <Download size={14} /> 匯出完整紀錄 (.json)
              </button>
              <button
                type="button"
                className="btn btn-primary"
                onClick={() => fileInputRef.current?.click()}
              >
                <FileUp size={14} /> 匯入 .txt / .json 批次下載
              </button>
              <input
                ref={fileInputRef}
                type="file"
                accept=".txt,.json"
                style={{ display: 'none' }}
                onChange={(e) => void handleImportFile(e)}
              />
            </div>
            {importMsg && <div className="alert-banner info" style={{ marginTop: '8px' }}>{importMsg}</div>}
            {importErr && <div className="alert-banner danger" style={{ marginTop: '8px' }}>{importErr}</div>}
          </div>
        </div>

        <div className="modal-footer">
          <button type="button" className="btn" onClick={onClose}>
            關閉
          </button>
        </div>
      </div>
    </div>
  );
};
