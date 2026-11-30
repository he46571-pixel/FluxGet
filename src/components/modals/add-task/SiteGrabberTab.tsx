import React from 'react';
import { Loader2, Search, ShieldCheck } from 'lucide-react';
import type { GrabbedLinkItem, SiteGrabResult } from '../../../ipc/types';
import { formatBytes } from '../../../utils/format';

interface SiteGrabberTabProps {
  grabUrl: string;
  setGrabUrl: (val: string) => void;
  grabPassword: string;
  setGrabPassword: (val: string) => void;
  grabMaxDepth: number;
  setGrabMaxDepth: (val: number) => void;
  grabLoading: boolean;
  grabResult: SiteGrabResult | null;
  grabError: string | null;
  grabGroupFilter: string;
  setGrabGroupFilter: (val: string) => void;
  grabSelectedExts: string[];
  setGrabSelectedExts: React.Dispatch<React.SetStateAction<string[]>>;
  grabSearchText: string;
  setGrabSearchText: (val: string) => void;
  grabSelectedUrls: string[];
  setGrabSelectedUrls: React.Dispatch<React.SetStateAction<string[]>>;
  grabExtCounts: Array<[string, number]>;
  filteredGrabItems: GrabbedLinkItem[];
  onRunGrabber: () => Promise<void>;
  onOpenCloudSafety: () => void;
}

export const SiteGrabberTab: React.FC<SiteGrabberTabProps> = ({
  grabUrl,
  setGrabUrl,
  grabPassword,
  setGrabPassword,
  grabMaxDepth,
  setGrabMaxDepth,
  grabLoading,
  grabResult,
  grabError,
  grabGroupFilter,
  setGrabGroupFilter,
  grabSelectedExts,
  setGrabSelectedExts,
  grabSearchText,
  setGrabSearchText,
  grabSelectedUrls,
  setGrabSelectedUrls,
  grabExtCounts,
  filteredGrabItems,
  onRunGrabber,
  onOpenCloudSafety,
}) => {
  return (
    <>
      <div className="form-field">
        <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px' }}>
          <span>輸入要掃描的網頁 / OpenList / Alist 網址 (自動擷取檔案、影音、壓縮檔與子目錄)</span>
          <button
            type="button"
            className="btn"
            style={{ height: '24px', fontSize: '11px', padding: '0 8px' }}
            onClick={onOpenCloudSafety}
          >
            <ShieldCheck size={12} /> 爬蟲與線程規則
          </button>
        </label>
        <div style={{ display: 'flex', gap: '8px' }}>
          <input
            type="text"
            autoFocus
            placeholder="https://openlist.example.com/ 或 https://example.com/downloads/"
            value={grabUrl}
            onChange={(e) => setGrabUrl(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault();
                void onRunGrabber();
              }
            }}
            className="input-control mono"
          />
          <button
            type="button"
            className="btn btn-primary"
            disabled={grabLoading || !grabUrl.trim()}
            onClick={() => void onRunGrabber()}
            style={{ flexShrink: 0 }}
          >
            {grabLoading ? <Loader2 size={14} /> : <Search size={14} />}
            掃描全頁連結
          </button>
        </div>
      </div>

      <div className="form-row-2">
        <div className="form-field" style={{ marginBottom: 0 }}>
          <label>OpenList / Alist 目錄存取密碼 (選填)</label>
          <input
            type="password"
            placeholder="公開目錄留空即可"
            value={grabPassword}
            onChange={(e) => setGrabPassword(e.target.value)}
            className="input-control"
          />
        </div>
        <div className="form-field" style={{ marginBottom: 0 }}>
          <label>子資料夾遞迴掃描深度 (OpenList / Alist)</label>
          <select
            className="select-control"
            value={grabMaxDepth}
            onChange={(e) => setGrabMaxDepth(Number(e.target.value))}
          >
            <option value={0}>僅當前資料夾（最快速，防限流）</option>
            <option value={1}>向下遞迴 1 層子資料夾（推薦）</option>
            <option value={2}>向下遞迴 2 層子資料夾</option>
            <option value={3}>向下遞迴 3 層子資料夾（檔案多較耗時）</option>
          </select>
        </div>
      </div>

      {grabError && <div className="alert-banner danger">{grabError}</div>}

      {grabResult && (
        <>
          <div className="panel-box" style={{ padding: '8px 10px', display: 'grid', gap: '8px' }}>
            <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexWrap: 'wrap' }}>
                <span className="badge badge-success">
                  {grabResult.detectedEngine === 'openlist'
                    ? 'OpenList / Alist API 智能爬蟲'
                    : '一般網頁靜態＋動態連結爬蟲'}
                </span>
                <span style={{ fontSize: '12px', color: 'var(--text-secondary)' }}>
                  共發現 {grabResult.items.length} 個檔案 · 已篩選 {filteredGrabItems.length} 個
                </span>
              </div>

              <div style={{ display: 'flex', gap: '6px', alignItems: 'center' }}>
                <input
                  type="text"
                  placeholder="關鍵字過濾檔名或路徑..."
                  value={grabSearchText}
                  onChange={(e) => setGrabSearchText(e.target.value)}
                  className="input-control"
                  style={{ width: '185px', minHeight: '28px', padding: '3px 8px', fontSize: '12px' }}
                />
                <button
                  type="button"
                  className="btn"
                  style={{ height: '28px', fontSize: '11.5px', whiteSpace: 'nowrap' }}
                  onClick={() => {
                    const visUrls = filteredGrabItems.map((it) => it.url);
                    const allChecked =
                      visUrls.length > 0 && visUrls.every((u) => grabSelectedUrls.includes(u));
                    if (allChecked) {
                      setGrabSelectedUrls((prev) => prev.filter((u) => !visUrls.includes(u)));
                    } else {
                      setGrabSelectedUrls((prev) => Array.from(new Set([...prev, ...visUrls])));
                    }
                  }}
                >
                  全選 / 取消目前結果
                </button>
              </div>
            </div>

            <div style={{ display: 'flex', gap: '5px', flexWrap: 'wrap' }}>
              {[
                { id: 'all', label: `全部分類 (${grabResult.items.length})` },
                { id: 'archive', label: '壓縮檔' },
                { id: 'video', label: '影音' },
                { id: 'audio', label: '音樂' },
                { id: 'application', label: '程式' },
                { id: 'diskImage', label: '映像檔' },
                { id: 'document', label: '文件/字幕' },
                { id: 'image', label: '圖片' },
              ].map((g) => (
                <button
                  key={g.id}
                  type="button"
                  className={`btn ${grabGroupFilter === g.id ? 'btn-primary' : ''}`}
                  style={{ height: '25px', fontSize: '11.5px', padding: '0 9px' }}
                  onClick={() => setGrabGroupFilter(g.id)}
                >
                  {g.label}
                </button>
              ))}
            </div>

            {grabExtCounts.length > 0 && (
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: '5px',
                  flexWrap: 'wrap',
                  paddingTop: '2px',
                  borderTop: '1px solid var(--border-subtle)',
                }}
              >
                <span style={{ fontSize: '11.5px', color: 'var(--text-muted)', marginRight: '2px' }}>
                  精確副檔名多選：
                </span>
                {grabSelectedExts.length > 0 && (
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '23px', fontSize: '11px', padding: '0 7px' }}
                    onClick={() => setGrabSelectedExts([])}
                  >
                    清除篩選
                  </button>
                )}
                {grabExtCounts.map(([ext, cnt]) => {
                  const active = grabSelectedExts.includes(ext);
                  return (
                    <button
                      key={ext}
                      type="button"
                      className={`btn ${active ? 'btn-primary' : ''}`}
                      style={{ height: '23px', fontSize: '11px', padding: '0 8px', textTransform: 'uppercase' }}
                      onClick={() =>
                        setGrabSelectedExts((prev) =>
                          active ? prev.filter((x) => x !== ext) : [...prev, ext],
                        )
                      }
                    >
                      .{ext} ({cnt})
                    </button>
                  );
                })}
              </div>
            )}
          </div>

          <div
            style={{
              border: '1px solid var(--border-subtle)',
              borderRadius: '10px',
              maxHeight: '220px',
              overflowY: 'auto',
              background: 'var(--bg-sidebar)',
            }}
          >
            {filteredGrabItems.length === 0 ? (
              <div style={{ padding: '20px', textAlign: 'center', color: 'var(--text-muted)', fontSize: '12px' }}>
                目前分類或副檔名條件下沒有符合的檔案連結。
              </div>
            ) : (
              filteredGrabItems.map((it) => {
                const checked = grabSelectedUrls.includes(it.url);
                return (
                  <label
                    key={it.url}
                    style={{
                      display: 'flex',
                      alignItems: 'center',
                      gap: '8px',
                      padding: '6px 10px',
                      borderBottom: '1px solid var(--border-subtle)',
                      cursor: 'pointer',
                      fontSize: '12px',
                    }}
                  >
                    <input
                      type="checkbox"
                      checked={checked}
                      onChange={() =>
                        setGrabSelectedUrls((prev) =>
                          checked ? prev.filter((u) => u !== it.url) : [...prev, it.url],
                        )
                      }
                    />
                    <span className="badge badge-accent" style={{ textTransform: 'uppercase', flexShrink: 0 }}>
                      .{it.ext}
                    </span>
                    <span
                      style={{
                        flex: 1,
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                        whiteSpace: 'nowrap',
                      }}
                      title={`${it.sourcePath ? `${it.sourcePath} — ` : ''}${it.url}`}
                    >
                      {it.sourcePath && it.sourcePath !== '/' ? `${it.sourcePath}/` : ''}
                      {it.filename}
                    </span>
                    {typeof it.sizeBytes === 'number' && it.sizeBytes > 0 && (
                      <span className="num-tabular" style={{ color: 'var(--text-muted)', fontSize: '11px', flexShrink: 0 }}>
                        {formatBytes(it.sizeBytes)}
                      </span>
                    )}
                  </label>
                );
              })
            )}
          </div>
        </>
      )}
    </>
  );
};
