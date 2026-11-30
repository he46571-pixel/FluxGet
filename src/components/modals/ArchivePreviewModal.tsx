import React, { useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  Archive,
  File as FileIcon,
  Folder,
  Loader2,
  Lock,
  Search,
  ShieldAlert,
  ShieldCheck,
  X,
} from 'lucide-react';
import { fluxClient } from '../../ipc/client';
import type { ArchivePreviewResult, ArchiveSecurityWarning } from '../../ipc/types';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { formatBytes } from '../../utils/format';

type SortKey = 'path' | 'uncompressedSize' | 'compressedSize';

const WARNING_CODE_LABEL: Record<string, string> = {
  double_extension: '雙副檔名偽裝',
  path_traversal: '路徑穿越 (..)',
  absolute_path: '絕對路徑寫入',
  rtl_override: 'Unicode RLO 檔名欺騙',
  executable_payload: '可執行檔載荷',
  script_payload: '腳本載荷',
  encrypted_entries: '加密條目',
};

function severityBadgeClass(sev: ArchiveSecurityWarning['severity']): string {
  if (sev === 'critical') return 'badge-danger';
  if (sev === 'warning') return 'badge-warning';
  return 'badge-accent';
}

export const ArchivePreviewModal: React.FC = () => {
  const target = useDownloadStore((s) => s.archivePreviewTarget);
  const closeArchivePreview = useDownloadStore((s) => s.closeArchivePreview);

  const [loading, setLoading] = useState(false);
  const [result, setResult] = useState<ArchivePreviewResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [searchText, setSearchText] = useState('');
  const [sortKey, setSortKey] = useState<SortKey>('path');
  const [onlyWarnings, setOnlyWarnings] = useState(false);

  useEffect(() => {
    if (!target) return;
    let cancelled = false;
    setLoading(true);
    setError(null);
    setResult(null);
    setSearchText('');
    setOnlyWarnings(false);

    const run =
      target.mode === 'remote'
        ? fluxClient.previewRemoteArchive(target.url, target.headers)
        : fluxClient.previewLocalArchive({
            taskId: target.taskId,
            filePath: target.filePath,
          });

    void run
      .then((res) => {
        if (!cancelled) setResult(res);
      })
      .catch((err) => {
        if (!cancelled) setError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });

    return () => {
      cancelled = true;
    };
  }, [target]);

  const filteredEntries = useMemo(() => {
    if (!result) return [];
    const q = searchText.trim().toLowerCase();
    const filtered = result.entries.filter((e) => {
      if (onlyWarnings && !(e.warnings && e.warnings.length > 0)) return false;
      if (q && !e.path.toLowerCase().includes(q) && !e.name.toLowerCase().includes(q)) {
        return false;
      }
      return true;
    });
    return [...filtered].sort((a, b) => {
      if (sortKey === 'uncompressedSize') return b.uncompressedSize - a.uncompressedSize;
      if (sortKey === 'compressedSize') return b.compressedSize - a.compressedSize;
      if (a.isDir !== b.isDir) return a.isDir ? -1 : 1;
      return a.path.localeCompare(b.path);
    });
  }, [result, searchText, sortKey, onlyWarnings]);

  if (!target) return null;

  const titleName =
    target.filename ||
    (target.mode === 'remote' ? target.url : target.filePath || target.taskId || '壓縮檔');

  return (
    <div className="modal-backdrop" onClick={closeArchivePreview}>
      <div
        className="modal-card"
        style={{ width: 'min(860px, 96vw)', height: 'min(700px, 90vh)' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px', minWidth: 0 }}>
            <Archive size={18} style={{ color: 'var(--accent-primary)', flexShrink: 0 }} />
            <h2 style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
              壓縮檔內容安全預覽：{titleName}
            </h2>
          </div>
          <button type="button" className="btn btn-icon btn-ghost" onClick={closeArchivePreview}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body" style={{ display: 'flex', flexDirection: 'column', gap: '10px', minHeight: 0 }}>
          {loading ? (
            <div style={{ padding: '48px', textAlign: 'center', color: 'var(--text-muted)' }}>
              <Loader2 size={20} />{' '}
              {target.mode === 'remote'
                ? '正在透過 HTTP Range EOCD 讀取遠端 ZIP 目錄（無須下載整檔）...'
                : '正在解析本機壓縮檔目錄與安全風險特徵...'}
            </div>
          ) : error ? (
            <div className="alert-banner danger">
              <AlertTriangle size={16} style={{ flexShrink: 0 }} />
              <span>無法預覽壓縮檔：{error}</span>
            </div>
          ) : result ? (
            <>
              {/* Summary & Security Risk Banner */}
              <div
                className={`alert-banner ${
                  result.riskLevel === 'danger'
                    ? 'danger'
                    : result.riskLevel === 'caution'
                      ? 'warning'
                      : 'info'
                }`}
                style={{ justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: '8px' }}
              >
                <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
                  {result.riskLevel === 'danger' ? (
                    <ShieldAlert size={16} />
                  ) : result.riskLevel === 'caution' ? (
                    <AlertTriangle size={16} />
                  ) : (
                    <ShieldCheck size={16} />
                  )}
                  <strong>
                    {result.riskLevel === 'danger'
                      ? '高風險警告：偵測到疑似偽裝雙副檔名、路徑穿越或字元欺騙！'
                      : result.riskLevel === 'caution'
                        ? `安全提醒：壓縮檔內含 ${result.warnings.length} 項需留意項目（可執行檔／腳本或加密條目）`
                        : '安全檢查通過：未發現可疑偽裝或危險載荷'}
                  </strong>
                </div>
                <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexWrap: 'wrap' }}>
                  <span className="badge badge-accent" style={{ textTransform: 'uppercase' }}>
                    {result.archiveType}
                  </span>
                  <span className="badge">
                    {result.previewMode === 'remote_range_eocd' ? '遠端 Range EOCD 預覽' : '本機檔案解析'}
                  </span>
                </div>
              </div>

              {/* Stats Row */}
              <div
                className="panel-box num-tabular"
                style={{
                  padding: '8px 12px',
                  flexDirection: 'row',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  flexWrap: 'wrap',
                  fontSize: '12px',
                }}
              >
                <span>
                  共 <strong>{result.totalEntries}</strong> 個條目
                  {result.truncated ? '（已達上限截斷）' : ''}
                </span>
                <span>
                  解壓總大小：<strong>{formatBytes(result.totalUncompressedBytes)}</strong>
                  {result.totalArchiveBytes ? ` · 壓縮包大小：${formatBytes(result.totalArchiveBytes)}` : ''}
                </span>
              </div>

              {/* Detailed Security Warnings */}
              {result.warnings.length > 0 && (
                <div
                  className="panel-box"
                  style={{
                    padding: '8px 10px',
                    maxHeight: '130px',
                    overflowY: 'auto',
                    gap: '5px',
                    background: 'var(--bg-sidebar)',
                  }}
                >
                  <div style={{ fontSize: '11.5px', fontWeight: 700, color: 'var(--text-secondary)' }}>
                    安全風險明細 ({result.warnings.length})
                  </div>
                  {result.warnings.map((w, idx) => (
                    <div
                      key={`${w.code}-${w.entryPath}-${idx}`}
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        gap: '7px',
                        fontSize: '11.5px',
                        flexWrap: 'wrap',
                      }}
                    >
                      <span className={`badge ${severityBadgeClass(w.severity)}`}>
                        {WARNING_CODE_LABEL[w.code] ?? w.code}
                      </span>
                      <span className="mono" style={{ color: 'var(--text-primary)' }}>
                        {w.entryPath}
                      </span>
                      <span style={{ color: 'var(--text-muted)' }}>— {w.message}</span>
                    </div>
                  ))}
                </div>
              )}

              {/* Search & Sort Toolbar */}
              <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
                <div className="search-box" style={{ flex: 1, minWidth: '200px', width: 'auto', height: '30px' }}>
                  <Search size={13} style={{ color: 'var(--text-muted)' }} />
                  <input
                    type="text"
                    placeholder="搜尋壓縮檔內路徑或檔名..."
                    value={searchText}
                    onChange={(e) => setSearchText(e.target.value)}
                  />
                </div>

                <div style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
                  {result.warnings.length > 0 && (
                    <button
                      type="button"
                      className={`btn ${onlyWarnings ? 'btn-primary' : ''}`}
                      style={{ height: '30px', fontSize: '11.5px' }}
                      onClick={() => setOnlyWarnings((v) => !v)}
                    >
                      <ShieldAlert size={12} /> 僅顯示有警告項目
                    </button>
                  )}
                  <select
                    aria-label="排序條目"
                    className="select-control"
                    style={{ width: 'auto', minHeight: '30px', height: '30px', padding: '0 8px', fontSize: '12px' }}
                    value={sortKey}
                    onChange={(e) => setSortKey(e.target.value as SortKey)}
                  >
                    <option value="path">依路徑排序</option>
                    <option value="uncompressedSize">依原始大小 (大→小)</option>
                    <option value="compressedSize">依壓縮大小 (大→小)</option>
                  </select>
                </div>
              </div>

              {/* Entries Tree List */}
              <div
                style={{
                  flex: 1,
                  minHeight: '160px',
                  border: '1px solid var(--border-subtle)',
                  borderRadius: '10px',
                  overflowY: 'auto',
                  background: 'var(--bg-sidebar)',
                }}
              >
                {filteredEntries.length === 0 ? (
                  <div style={{ padding: '28px', textAlign: 'center', color: 'var(--text-muted)', fontSize: '12.5px' }}>
                    沒有符合條件的壓縮檔條目。
                  </div>
                ) : (
                  filteredEntries.map((entry, idx) => (
                    <div
                      key={`${entry.path}-${idx}`}
                      style={{
                        display: 'flex',
                        alignItems: 'center',
                        justifyContent: 'space-between',
                        gap: '10px',
                        padding: '6px 11px',
                        borderBottom: '1px solid var(--border-subtle)',
                        fontSize: '12px',
                      }}
                    >
                      <div style={{ display: 'flex', alignItems: 'center', gap: '7px', minWidth: 0, flex: 1 }}>
                        {entry.isDir ? (
                          <Folder size={14} style={{ color: 'var(--status-warning)', flexShrink: 0 }} />
                        ) : (
                          <FileIcon size={14} style={{ color: 'var(--accent-text)', flexShrink: 0 }} />
                        )}
                        <span
                          className="mono"
                          style={{
                            overflow: 'hidden',
                            textOverflow: 'ellipsis',
                            whiteSpace: 'nowrap',
                            fontWeight: entry.isDir ? 600 : 400,
                          }}
                          title={entry.path}
                        >
                          {entry.path}
                        </span>
                        {entry.encrypted && (
                          <span className="badge badge-warning" title="已加密條目">
                            <Lock size={9} /> 加密
                          </span>
                        )}
                        {(entry.warnings ?? []).map((code) => (
                          <span key={code} className="badge badge-danger" style={{ fontSize: '10px' }}>
                            {WARNING_CODE_LABEL[code] ?? code}
                          </span>
                        ))}
                      </div>

                      <div className="num-tabular" style={{ display: 'flex', alignItems: 'center', gap: '10px', flexShrink: 0, color: 'var(--text-secondary)', fontSize: '11.5px' }}>
                        {!entry.isDir && (
                          <>
                            <span title="解壓後大小">{formatBytes(entry.uncompressedSize)}</span>
                            {entry.compressedSize > 0 && (
                              <span style={{ color: 'var(--text-muted)' }} title="壓縮後大小">
                                ({formatBytes(entry.compressedSize)})
                              </span>
                            )}
                          </>
                        )}
                        {entry.crc32 && (
                          <span className="mono" style={{ color: 'var(--text-muted)', fontSize: '10.5px' }}>
                            {entry.crc32}
                          </span>
                        )}
                      </div>
                    </div>
                  ))
                )}
              </div>
            </>
          ) : null}
        </div>

        <div className="modal-footer">
          <button type="button" className="btn btn-primary" onClick={closeArchivePreview}>
            關閉預覽
          </button>
        </div>
      </div>
    </div>
  );
};
