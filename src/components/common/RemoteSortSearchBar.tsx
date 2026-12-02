import React, { useEffect, useState } from 'react';
import {
  ArrowDownAZ,
  ArrowDownWideNarrow,
  ArrowUpAZ,
  ArrowUpNarrowWide,
  Database,
  Filter,
  Folder,
  RefreshCw,
  RotateCcw,
  Search,
  X,
} from 'lucide-react';
import type { RemoteBrowserFilterState } from '../../hooks/useRemoteBrowser';
import type { RemoteMatchMode, RemoteSearchScope, RemoteSortField } from '../../ipc/types';

export interface RemoteSortSearchBarProps {
  query: RemoteBrowserFilterState;
  onChange: (patch: Partial<RemoteBrowserFilterState>, autoReload?: boolean) => void;
  onRefresh: () => void;
  onReset?: () => void;
  allowScopes?: boolean;
  showSizeDateFilters?: boolean;
  compact?: boolean;
  loading?: boolean;
  fromCache?: boolean;
  cachedAtMs?: number | null;
  truncated?: boolean;
  totalMatched?: number;
  itemCount?: number;
}

const EXT_GROUPS: Array<{ token: string; label: string }> = [
  { token: '@video', label: '影音' },
  { token: '@audio', label: '音訊' },
  { token: '@archive', label: '壓縮檔' },
  { token: '@document', label: '文件' },
  { token: '@image', label: '圖片' },
  { token: '@application', label: '程式' },
  { token: '@diskImage', label: '映像檔' },
];

function formatDateInputValue(ms: number | null): string {
  if (!ms) return '';
  const d = new Date(ms);
  if (Number.isNaN(d.getTime())) return '';
  return d.toISOString().slice(0, 10);
}

function parseDateInputStartMs(val: string): number | null {
  if (!val) return null;
  const ms = Date.parse(`${val}T00:00:00`);
  return Number.isNaN(ms) ? null : ms;
}

function parseDateInputEndMs(val: string): number | null {
  if (!val) return null;
  const ms = Date.parse(`${val}T23:59:59.999`);
  return Number.isNaN(ms) ? null : ms;
}

export const RemoteSortSearchBar: React.FC<RemoteSortSearchBarProps> = ({
  query,
  onChange,
  onRefresh,
  onReset,
  allowScopes = true,
  showSizeDateFilters = true,
  compact = false,
  loading = false,
  fromCache = false,
  cachedAtMs = null,
  truncated = false,
  totalMatched,
  itemCount,
}) => {
  const [searchDraft, setSearchDraft] = useState(query.searchQuery);
  const [filtersOpen, setFiltersOpen] = useState(false);
  const [customExtInput, setCustomExtInput] = useState('');

  useEffect(() => {
    setSearchDraft(query.searchQuery);
  }, [query.searchQuery]);

  const activeFilterCount =
    query.extFilters.length +
    (query.minSizeBytes !== null ? 1 : 0) +
    (query.maxSizeBytes !== null ? 1 : 0) +
    (query.modifiedAfterMs !== null ? 1 : 0) +
    (query.modifiedBeforeMs !== null ? 1 : 0) +
    (query.matchMode !== 'contains' ? 1 : 0) +
    (query.searchScope !== 'currentDir' ? 1 : 0);

  const commitSearch = (nextText = searchDraft) => {
    onChange({ searchQuery: nextText }, true);
  };

  const toggleExtToken = (token: string) => {
    const normalized = token.trim().toLowerCase();
    if (!normalized) return;
    const exists = query.extFilters.includes(normalized);
    const next = exists
      ? query.extFilters.filter((x) => x !== normalized)
      : [...query.extFilters, normalized];
    onChange({ extFilters: next }, true);
  };

  const handleAddCustomExt = () => {
    const cleaned = customExtInput
      .split(/[,\s]+/)
      .map((s) => s.trim().replace(/^\./, '').toLowerCase())
      .filter(Boolean);
    if (cleaned.length === 0) return;
    const next = Array.from(new Set([...query.extFilters, ...cleaned]));
    setCustomExtInput('');
    onChange({ extFilters: next }, true);
  };

  const isNameSort = query.sortBy === 'name' || query.sortBy === 'ext';
  const SortDirIcon =
    query.sortDir === 'asc'
      ? isNameSort
        ? ArrowUpAZ
        : ArrowUpNarrowWide
      : isNameSort
        ? ArrowDownAZ
        : ArrowDownWideNarrow;

  return (
    <div style={{ display: 'grid', gap: compact ? '6px' : '8px' }}>
      {compact ? (
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            gap: '6px',
            flexWrap: 'wrap',
          }}
        >
          <div
            className="search-box"
            style={{
              flex: '1 1 140px',
              minWidth: '120px',
              width: 'auto',
              height: '27px',
            }}
          >
            <Search size={13} style={{ color: 'var(--text-muted)', flexShrink: 0 }} />
            <input
              type="text"
              placeholder={
                query.matchMode === 'regex'
                  ? 'Regex 搜尋 (如 ^report_\\d+\\.pdf$)'
                  : query.matchMode === 'wildcard'
                    ? '萬用字元 (*.iso, part_??.*)'
                    : query.matchMode === 'exact'
                      ? '精確比對完整檔名...'
                      : '搜尋資料夾...'
              }
              value={searchDraft}
              onChange={(e) => {
                setSearchDraft(e.target.value);
                if (e.target.value === '') {
                  onChange({ searchQuery: '' }, true);
                }
              }}
              onKeyDown={(e) => {
                if (e.key === 'Enter') {
                  e.preventDefault();
                  commitSearch();
                }
              }}
            />
            {searchDraft && (
              <button
                type="button"
                className="btn btn-icon btn-ghost"
                style={{ width: '20px', height: '20px' }}
                onClick={() => {
                  setSearchDraft('');
                  commitSearch('');
                }}
                title="清除搜尋字詞"
              >
                <X size={12} />
              </button>
            )}
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: '5px', flexWrap: 'wrap', flexShrink: 0 }}>
            <select
              aria-label="排序欄位"
              className="select-control"
              style={{
                width: 'auto',
                minHeight: '27px',
                height: '27px',
                padding: '0 8px',
                fontSize: '11.5px',
                flexShrink: 0,
              }}
              value={query.sortBy}
              onChange={(e) => onChange({ sortBy: e.target.value as RemoteSortField }, true)}
              title="排序依據"
            >
              <option value="name">名稱</option>
              <option value="modifiedTime">修改時間</option>
              {!query.onlyFolders && <option value="size">檔案大小</option>}
              {!query.onlyFolders && <option value="ext">類型 / 副檔名</option>}
            </select>

            <button
              type="button"
              className="btn btn-icon"
              style={{ height: '27px', width: '27px', flexShrink: 0 }}
              onClick={() =>
                onChange({ sortDir: query.sortDir === 'asc' ? 'desc' : 'asc' }, true)
              }
              title={query.sortDir === 'asc' ? '目前升冪 (點此切換降冪)' : '目前降冪 (點此切換升冪)'}
            >
              <SortDirIcon size={13} />
            </button>

            <button
              type="button"
              className="btn btn-icon"
              style={{ height: '27px', width: '27px', flexShrink: 0 }}
              disabled={loading}
              onClick={onRefresh}
              title="強制重新整理並清除快取"
            >
              <RefreshCw size={13} />
            </button>
          </div>
        </div>
      ) : (
        <>
          {/* Row 1: Search Box, Match Mode & Search Scope (Never overlaps Sort controls) */}
          <div className="remote-search-row">
            <div
              className="search-box"
              style={{
                flex: '1 1 200px',
                minWidth: '180px',
                width: 'auto',
                height: '30px',
              }}
            >
              <Search size={13} style={{ color: 'var(--text-muted)', flexShrink: 0 }} />
              <input
                type="text"
                placeholder={
                  query.matchMode === 'regex'
                    ? 'Regex 搜尋 (如 ^report_\\d+\\.pdf$)'
                    : query.matchMode === 'wildcard'
                      ? '萬用字元 (*.iso, part_??.*)'
                      : query.matchMode === 'exact'
                        ? '精確比對完整檔名...'
                        : '精準搜尋檔名 / 路徑...'
                }
                value={searchDraft}
                onChange={(e) => setSearchDraft(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    commitSearch();
                  }
                }}
              />
              {searchDraft && (
                <button
                  type="button"
                  className="btn btn-icon btn-ghost"
                  style={{ width: '20px', height: '20px' }}
                  onClick={() => {
                    setSearchDraft('');
                    commitSearch('');
                  }}
                  title="清除搜尋字詞"
                >
                  <X size={12} />
                </button>
              )}
            </div>

            <button
              type="button"
              className="btn btn-primary"
              style={{ height: '30px', padding: '0 10px', fontSize: '12px', flexShrink: 0 }}
              onClick={() => commitSearch()}
              disabled={loading}
            >
              搜尋
            </button>

            <select
              aria-label="比對模式"
              className="select-control"
              style={{
                width: 'auto',
                minHeight: '30px',
                height: '30px',
                padding: '0 8px',
                fontSize: '12px',
                flexShrink: 0,
              }}
              value={query.matchMode}
              onChange={(e) => onChange({ matchMode: e.target.value as RemoteMatchMode }, true)}
              title="搜尋比對模式"
            >
              <option value="contains">包含 (Contains)</option>
              <option value="exact">完全符合 (Exact)</option>
              <option value="wildcard">萬用字元 (* / ?)</option>
              <option value="regex">正規表達式 (Regex)</option>
            </select>

            {allowScopes && (
              <select
                aria-label="搜尋範圍"
                className="select-control"
                style={{
                  width: 'auto',
                  minHeight: '30px',
                  height: '30px',
                  padding: '0 8px',
                  fontSize: '12px',
                  flexShrink: 0,
                }}
                value={query.searchScope}
                onChange={(e) => onChange({ searchScope: e.target.value as RemoteSearchScope }, true)}
                title="搜尋範圍"
              >
                <option value="currentDir">僅目前目錄</option>
                <option value="recursive">含子資料夾 (遞迴)</option>
                <option value="global">全空間搜尋</option>
              </select>
            )}
          </div>

          {/* Row 2: Sort Field, Direction, Folders-First, Precision Filters & Refresh */}
          <div className="remote-sort-row">
            <div style={{ display: 'flex', alignItems: 'center', gap: '5px', flexWrap: 'wrap' }}>
              <select
                aria-label="排序欄位"
                className="select-control"
                style={{
                  width: 'auto',
                  minHeight: '30px',
                  height: '30px',
                  padding: '0 8px',
                  fontSize: '12px',
                  flexShrink: 0,
                }}
                value={query.sortBy}
                onChange={(e) => onChange({ sortBy: e.target.value as RemoteSortField }, true)}
                title="排序依據"
              >
                <option value="name">名稱</option>
                <option value="modifiedTime">修改時間</option>
                {!query.onlyFolders && <option value="size">檔案大小</option>}
                {!query.onlyFolders && <option value="ext">類型 / 副檔名</option>}
              </select>

              <button
                type="button"
                className="btn btn-icon"
                style={{ height: '30px', width: '30px', flexShrink: 0 }}
                onClick={() =>
                  onChange({ sortDir: query.sortDir === 'asc' ? 'desc' : 'asc' }, true)
                }
                title={query.sortDir === 'asc' ? '目前升冪 (點此切換降冪)' : '目前降冪 (點此切換升冪)'}
              >
                <SortDirIcon size={13} />
              </button>

              {!query.onlyFolders && (
                <button
                  type="button"
                  className={`btn ${query.foldersFirst ? 'btn-primary' : ''}`}
                  style={{ height: '30px', padding: '0 9px', fontSize: '11.5px', flexShrink: 0 }}
                  onClick={() => onChange({ foldersFirst: !query.foldersFirst }, true)}
                  title="資料夾優先置頂"
                >
                  <Folder size={12} /> 資料夾置頂
                </button>
              )}

              {showSizeDateFilters && (
                <button
                  type="button"
                  className={`btn ${filtersOpen || activeFilterCount > 0 ? 'btn-primary' : ''}`}
                  style={{ height: '30px', padding: '0 9px', fontSize: '11.5px', flexShrink: 0 }}
                  onClick={() => setFiltersOpen((v) => !v)}
                  title="展開精準篩選（副檔名、大小區間、修改日期）"
                >
                  <Filter size={12} /> 進階篩選
                  {activeFilterCount > 0 ? ` (${activeFilterCount})` : ''}
                </button>
              )}

              <button
                type="button"
                className="btn btn-icon"
                style={{ height: '30px', width: '30px', flexShrink: 0 }}
                disabled={loading}
                onClick={onRefresh}
                title="強制重新整理並清除快取"
              >
                <RefreshCw size={13} />
              </button>
            </div>

            {(fromCache || truncated || typeof totalMatched === 'number') && (
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: '7px',
                  flexWrap: 'wrap',
                  fontSize: '11.5px',
                  color: 'var(--text-muted)',
                }}
              >
                {typeof itemCount === 'number' && typeof totalMatched === 'number' && (
                  <span className="num-tabular">
                    顯示 {itemCount} / 符合 {totalMatched} 筆
                  </span>
                )}
                {fromCache && (
                  <span
                    className="badge badge-accent"
                    title={
                      cachedAtMs
                        ? `來自本地 SQLite 索引快取 (${new Date(cachedAtMs).toLocaleTimeString()})`
                        : '來自本地 SQLite 索引快取'
                    }
                  >
                    <Database size={10} /> 本地快取
                  </span>
                )}
                {truncated && (
                  <span className="badge badge-warning">
                    結果已達上限截斷，建議縮小範圍或使用關鍵字篩選
                  </span>
                )}
                {activeFilterCount > 0 && onReset && (
                  <button
                    type="button"
                    className="btn btn-ghost"
                    style={{ height: '24px', padding: '0 7px', fontSize: '11px' }}
                    onClick={() => {
                      setSearchDraft('');
                      onReset();
                    }}
                  >
                    <RotateCcw size={11} /> 重設篩選
                  </button>
                )}
              </div>
            )}
          </div>
        </>
      )}

      {/* Collapsible Precision Filters Panel */}
      {showSizeDateFilters && !compact && filtersOpen && (
        <div
          className="panel-box"
          style={{
            padding: '10px 12px',
            gap: '9px',
            background: 'var(--bg-sidebar)',
            fontSize: '12px',
          }}
        >
          {/* Extension Group Pills */}
          <div style={{ display: 'flex', alignItems: 'center', gap: '5px', flexWrap: 'wrap' }}>
            <span style={{ color: 'var(--text-secondary)', fontWeight: 600, marginRight: '2px' }}>
              類型 / 副檔名：
            </span>
            {EXT_GROUPS.map((g) => {
              const active = query.extFilters.includes(g.token);
              return (
                <button
                  key={g.token}
                  type="button"
                  className={`btn ${active ? 'btn-primary' : ''}`}
                  style={{ height: '24px', padding: '0 8px', fontSize: '11px' }}
                  onClick={() => toggleExtToken(g.token)}
                >
                  {g.label}
                </button>
              );
            })}
            <div style={{ display: 'inline-flex', alignItems: 'center', gap: '4px', marginLeft: '4px' }}>
              <input
                type="text"
                className="input-control mono"
                style={{ width: '130px', minHeight: '24px', height: '24px', padding: '2px 7px', fontSize: '11.5px' }}
                placeholder="自訂如 iso,mkv"
                value={customExtInput}
                onChange={(e) => setCustomExtInput(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    handleAddCustomExt();
                  }
                }}
              />
              <button
                type="button"
                className="btn"
                style={{ height: '24px', padding: '0 7px', fontSize: '11px' }}
                onClick={handleAddCustomExt}
              >
                + 加入
              </button>
            </div>
          </div>

          {/* Active Custom Extension Chips */}
          {query.extFilters.some((e) => !e.startsWith('@')) && (
            <div style={{ display: 'flex', alignItems: 'center', gap: '5px', flexWrap: 'wrap' }}>
              <span style={{ color: 'var(--text-muted)', fontSize: '11px' }}>已選副檔名：</span>
              {query.extFilters
                .filter((e) => !e.startsWith('@'))
                .map((ext) => (
                  <button
                    key={ext}
                    type="button"
                    className="btn btn-primary"
                    style={{ height: '22px', padding: '0 7px', fontSize: '11px' }}
                    onClick={() => toggleExtToken(ext)}
                    title="點擊移除"
                  >
                    .{ext} <X size={10} />
                  </button>
                ))}
            </div>
          )}

          {/* Size & Date Bounds */}
          <div
            style={{
              display: 'grid',
              gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))',
              gap: '8px',
            }}
          >
            <div className="form-field" style={{ gap: '3px' }}>
              <label style={{ fontSize: '11px' }}>最小大小 (MB)</label>
              <input
                type="number"
                min={0}
                step={1}
                className="input-control num-tabular"
                style={{ minHeight: '28px', padding: '3px 8px', fontSize: '12px' }}
                placeholder="不限"
                value={
                  query.minSizeBytes !== null
                    ? String(Math.round((query.minSizeBytes / 1_048_576) * 100) / 100)
                    : ''
                }
                onChange={(e) => {
                  const raw = e.target.value.trim();
                  const num = Number(raw);
                  onChange(
                    {
                      minSizeBytes:
                        raw === '' || Number.isNaN(num) || num < 0
                          ? null
                          : Math.round(num * 1_048_576),
                    },
                    true,
                  );
                }}
              />
            </div>

            <div className="form-field" style={{ gap: '3px' }}>
              <label style={{ fontSize: '11px' }}>最大大小 (MB)</label>
              <input
                type="number"
                min={0}
                step={1}
                className="input-control num-tabular"
                style={{ minHeight: '28px', padding: '3px 8px', fontSize: '12px' }}
                placeholder="不限"
                value={
                  query.maxSizeBytes !== null
                    ? String(Math.round((query.maxSizeBytes / 1_048_576) * 100) / 100)
                    : ''
                }
                onChange={(e) => {
                  const raw = e.target.value.trim();
                  const num = Number(raw);
                  onChange(
                    {
                      maxSizeBytes:
                        raw === '' || Number.isNaN(num) || num < 0
                          ? null
                          : Math.round(num * 1_048_576),
                    },
                    true,
                  );
                }}
              />
            </div>

            <div className="form-field" style={{ gap: '3px' }}>
              <label style={{ fontSize: '11px' }}>修改日期起 (After)</label>
              <input
                type="date"
                className="input-control"
                style={{ minHeight: '28px', padding: '3px 8px', fontSize: '12px' }}
                value={formatDateInputValue(query.modifiedAfterMs)}
                onChange={(e) =>
                  onChange({ modifiedAfterMs: parseDateInputStartMs(e.target.value) }, true)
                }
              />
            </div>

            <div className="form-field" style={{ gap: '3px' }}>
              <label style={{ fontSize: '11px' }}>修改日期迄 (Before)</label>
              <input
                type="date"
                className="input-control"
                style={{ minHeight: '28px', padding: '3px 8px', fontSize: '12px' }}
                value={formatDateInputValue(query.modifiedBeforeMs)}
                onChange={(e) =>
                  onChange({ modifiedBeforeMs: parseDateInputEndMs(e.target.value) }, true)
                }
              />
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
