import React, { useState } from 'react';
import {
  AlertTriangle,
  Archive,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  FolderOpen,
  GitBranch,
  Globe,
  Loader2,
  ShieldAlert,
  Sparkles,
  Terminal,
  Trash2,
  Wand2,
  Zap,
} from 'lucide-react';
import { fluxClient, isMediaPlatformUrl, isTauriRuntime } from '../../../ipc/client';
import type {
  Category,
  CleanedFilenameResult,
  GdriveFolderExpandResult,
  MirrorProbeResult,
  ProbeResult,
} from '../../../ipc/types';
import { useDownloadStore } from '../../../stores/useDownloadStore';
import { categoryLabel, formatBytes } from '../../../utils/format';
import { AutoUploadSelector } from './AutoUploadSelector';
import {
  buildRequestHeaders,
  fallbackParseCommand,
  looksLikeCommandSnippet,
  type AutoUploadFormState,
} from './types';

interface DirectDownloadTabProps {
  url: string;
  setUrl: (val: string) => void;
  filename: string;
  setFilename: (val: string) => void;
  saveDir: string;
  setSaveDir: (val: string) => void;
  category: Category;
  setCategory: (val: Category) => void;
  maxConnections: number;
  setMaxConnections: (val: number) => void;
  forceMax: boolean;
  setForceMax: (val: boolean) => void;
  speedLimitMb: number;
  setSpeedLimitMb: (val: number) => void;
  cookie: string;
  setCookie: (val: string) => void;
  referer: string;
  setReferer: (val: string) => void;
  userAgent: string;
  setUserAgent: (val: string) => void;
  extraHeaders: Record<string, string>;
  setExtraHeaders: (val: Record<string, string>) => void;
  expectedSha256: string;
  setExpectedSha256: (val: string) => void;
  proxyOverride: string;
  setProxyOverride: (val: string) => void;
  mirrorUrlsText: string;
  setMirrorUrlsText: (val: string) => void;
  startImmediately: boolean;
  setStartImmediately: (val: boolean) => void;
  showAdvanced: boolean;
  setShowAdvanced: React.Dispatch<React.SetStateAction<boolean>>;
  probing: boolean;
  probeInfo: ProbeResult | null;
  probeError: string | null;
  gdriveFolderLoading: boolean;
  gdriveFolderResult: GdriveFolderExpandResult | null;
  gdriveFolderError: string | null;
  gdriveSelectedIds: string[];
  setGdriveSelectedIds: React.Dispatch<React.SetStateAction<string[]>>;
  directSafetyAdvice: { threads: number; text: string } | null;
  autoUploadState: AutoUploadFormState;
  onAutoUploadChange: (patch: Partial<AutoUploadFormState>) => void;
  onPickSaveDir: () => Promise<void>;
  onFillLabPreset: (preset: '128mb-turbo' | '256mb-extreme' | '48mb-antiban', threads: number) => void;
  onSwitchToMedia: (targetUrl: string) => void;
  onOpenCloudSafety: () => void;
}

export const DirectDownloadTab: React.FC<DirectDownloadTabProps> = ({
  url,
  setUrl,
  filename,
  setFilename,
  saveDir,
  setSaveDir,
  category,
  setCategory,
  maxConnections,
  setMaxConnections,
  forceMax,
  setForceMax,
  speedLimitMb,
  setSpeedLimitMb,
  cookie,
  setCookie,
  referer,
  setReferer,
  userAgent,
  setUserAgent,
  extraHeaders,
  setExtraHeaders,
  expectedSha256,
  setExpectedSha256,
  proxyOverride,
  setProxyOverride,
  mirrorUrlsText,
  setMirrorUrlsText,
  startImmediately,
  setStartImmediately,
  showAdvanced,
  setShowAdvanced,
  probing,
  probeInfo,
  probeError,
  gdriveFolderLoading,
  gdriveFolderResult,
  gdriveFolderError,
  gdriveSelectedIds,
  setGdriveSelectedIds,
  directSafetyAdvice,
  autoUploadState,
  onAutoUploadChange,
  onPickSaveDir,
  onFillLabPreset,
  onSwitchToMedia,
  onOpenCloudSafety,
}) => {
  const inTauri = isTauriRuntime();
  const openArchivePreview = useDownloadStore((s) => s.openArchivePreview);
  const isDirectMediaHint = isMediaPlatformUrl(url);
  const trimmedUrl = url.trim();
  const isZipPreviewCandidate =
    (trimmedUrl.startsWith('http://') || trimmedUrl.startsWith('https://')) &&
    (/\.zip(\?|$)/i.test(trimmedUrl) ||
      (probeInfo?.filename ?? '').toLowerCase().endsWith('.zip') ||
      filename.trim().toLowerCase().endsWith('.zip'));
  const [parsedCommandHint, setParsedCommandHint] = useState<string | null>(null);
  const [newHeaderKey, setNewHeaderKey] = useState('');
  const [newHeaderVal, setNewHeaderVal] = useState('');
  const [cleaningFilename, setCleaningFilename] = useState(false);
  const [cleanResult, setCleanResult] = useState<CleanedFilenameResult | null>(null);
  const [cleanError, setCleanError] = useState<string | null>(null);
  const [probingMirrors, setProbingMirrors] = useState(false);
  const [mirrorProbeResult, setMirrorProbeResult] = useState<MirrorProbeResult | null>(null);
  const [mirrorProbeError, setMirrorProbeError] = useState<string | null>(null);

  const handleCleanFilename = async () => {
    const rawName = (filename.trim() || probeInfo?.filename || '').trim();
    if (!rawName && !trimmedUrl) return;
    setCleaningFilename(true);
    setCleanError(null);
    try {
      const targetName =
        rawName || trimmedUrl.split('/').pop()?.split('?')[0] || 'download.bin';
      const res = await fluxClient.aiCleanFilename(targetName, trimmedUrl || undefined, undefined, true);
      setCleanResult(res);
    } catch (err) {
      setCleanError(err instanceof Error ? err.message : String(err));
    } finally {
      setCleaningFilename(false);
    }
  };

  const handleProbeMirrors = async () => {
    if (!trimmedUrl.startsWith('http://') && !trimmedUrl.startsWith('https://')) {
      setMirrorProbeError('請先輸入有效的 http/https 主下載連結');
      return;
    }
    const mirrors = mirrorUrlsText
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter((s) => s.startsWith('http://') || s.startsWith('https://'));
    if (mirrors.length === 0) {
      setMirrorProbeError('請至少輸入一個有效的 http/https 備援鏡像 URL');
      return;
    }
    setProbingMirrors(true);
    setMirrorProbeError(null);
    try {
      const headers = buildRequestHeaders({ cookie, referer, userAgent, extraHeaders });
      const res = await fluxClient.probeMirrors(
        trimmedUrl,
        mirrors,
        headers,
        proxyOverride.trim() || undefined,
      );
      setMirrorProbeResult(res);
    } catch (err) {
      setMirrorProbeError(err instanceof Error ? err.message : String(err));
    } finally {
      setProbingMirrors(false);
    }
  };

  const applyParsedCommand = async (raw: string) => {
    try {
      const parsed = inTauri
        ? await fluxClient.parseCurlCommand(raw)
        : fallbackParseCommand(raw);
      if (!parsed || !parsed.url) {
        setUrl(raw);
        return;
      }

      setUrl(parsed.url);
      if (parsed.filename) {
        setFilename(parsed.filename);
      }

      let foundCookie = parsed.cookie ?? '';
      let foundReferer = parsed.referer ?? '';
      let foundUa = parsed.userAgent ?? '';
      const remaining: Record<string, string> = {};

      for (const [k, v] of Object.entries(parsed.headers ?? {})) {
        const kl = k.toLowerCase();
        if (kl === 'cookie') {
          if (!foundCookie) foundCookie = v;
        } else if (kl === 'referer') {
          if (!foundReferer) foundReferer = v;
        } else if (kl === 'user-agent') {
          if (!foundUa) foundUa = v;
        } else {
          remaining[k] = v;
        }
      }

      if (foundCookie) setCookie(foundCookie);
      if (foundReferer) setReferer(foundReferer);
      if (foundUa) setUserAgent(foundUa);
      if (Object.keys(remaining).length > 0) {
        setExtraHeaders({ ...extraHeaders, ...remaining });
      }
      if (foundCookie || foundReferer || foundUa || Object.keys(remaining).length > 0) {
        setShowAdvanced(true);
      }

      const hdrCount =
        Object.keys(remaining).length +
        (foundCookie ? 1 : 0) +
        (foundReferer ? 1 : 0) +
        (foundUa ? 1 : 0);
      setParsedCommandHint(
        `已自動解析 ${parsed.kind === 'powershell' ? 'PowerShell Invoke-WebRequest' : 'cURL'} 指令（匯入 ${hdrCount} 項標頭／Cookie）`,
      );
    } catch {
      const fb = fallbackParseCommand(raw);
      if (fb?.url) {
        setUrl(fb.url);
        if (fb.cookie) setCookie(fb.cookie);
        if (fb.referer) setReferer(fb.referer);
        if (fb.userAgent) setUserAgent(fb.userAgent);
        if (Object.keys(fb.headers).length > 0) {
          setExtraHeaders({ ...extraHeaders, ...fb.headers });
        }
        setShowAdvanced(true);
        setParsedCommandHint('已自動解析指令並匯入網址與標頭');
      } else {
        setUrl(raw);
      }
    }
  };

  const handleDirectUrlChange = (val: string) => {
    setParsedCommandHint(null);
    if (looksLikeCommandSnippet(val)) {
      void applyParsedCommand(val);
      return;
    }
    setUrl(val);
  };

  const extraHeaderEntries = Object.entries(extraHeaders);

  return (
    <>
      <div className="form-field">
        <label>
          <span>下載網址 (HTTP / HTTPS，或貼上 cURL / Invoke-WebRequest 指令)</span>
          {probing && (
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: '4px', color: 'var(--accent-text)' }}>
              <Loader2 size={12} /> 正在探測伺服器 Range 支援度...
            </span>
          )}
        </label>
        <input
          id="add-task-url-input"
          type="text"
          required
          autoFocus
          placeholder="https://example.com/archive.zip 或貼上 curl '...' / Invoke-WebRequest -Uri ..."
          value={url}
          onChange={(e) => handleDirectUrlChange(e.target.value)}
          onPaste={(e) => {
            const pasted = e.clipboardData.getData('text');
            if (pasted && looksLikeCommandSnippet(pasted)) {
              e.preventDefault();
              void applyParsedCommand(pasted);
            }
          }}
          className="input-control mono"
        />
        {parsedCommandHint && (
          <div className="alert-banner info" style={{ alignItems: 'center' }}>
            <Terminal size={14} style={{ flexShrink: 0 }} />
            <span>{parsedCommandHint}</span>
          </div>
        )}
        {isDirectMediaHint && (
          <div className="alert-banner info" style={{ justifyContent: 'space-between', alignItems: 'center' }}>
            <span>偵測到 YouTube / 影音平台或串流網址，建議切換至「影音平台下載」以選擇 4K/1080p 或 MP3。</span>
            <button
              type="button"
              className="btn btn-primary"
              style={{ height: '26px', fontSize: '11.5px', flexShrink: 0 }}
              onClick={() => onSwitchToMedia(url)}
            >
              切換至影音解析
            </button>
          </div>
        )}
        <div style={{ display: 'flex', gap: '6px', flexWrap: 'wrap', marginTop: '4px' }}>
          <button
            type="button"
            className="btn"
            style={{ height: '25px', fontSize: '11.5px', padding: '0 8px' }}
            onClick={() => onFillLabPreset('128mb-turbo', 16)}
          >
            <Zap size={12} /> 128MB 動態切分實測
          </button>
          <button
            type="button"
            className="btn"
            style={{ height: '25px', fontSize: '11.5px', padding: '0 8px' }}
            onClick={() => onFillLabPreset('256mb-extreme', 32)}
          >
            <Sparkles size={12} /> 256MB 極速實測
          </button>
          <button
            type="button"
            className="btn"
            style={{ height: '25px', fontSize: '11.5px', padding: '0 8px' }}
            onClick={() => onFillLabPreset('48mb-antiban', 24)}
          >
            <ShieldAlert size={12} /> 48MB 防封鎖 429 實測
          </button>
          {isZipPreviewCandidate && inTauri && (
            <button
              type="button"
              className="btn btn-primary"
              style={{ height: '25px', fontSize: '11.5px', padding: '0 9px' }}
              onClick={() =>
                openArchivePreview({
                  mode: 'remote',
                  url: trimmedUrl,
                  headers: buildRequestHeaders({ cookie, referer, userAgent, extraHeaders }),
                  filename: filename.trim() || probeInfo?.filename || undefined,
                })
              }
            >
              <Archive size={12} /> 預覽壓縮包內容
            </button>
          )}
        </div>
      </div>

      {probeInfo && (
        <div className="alert-banner info" style={{ justifyContent: 'space-between', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
            <CheckCircle2 size={15} style={{ flexShrink: 0 }} />
            <strong>探測成功：</strong>
            <span className="num-tabular">大小 {formatBytes(probeInfo.totalBytes)}</span>
            <span>·</span>
            <span>
              {probeInfo.supportsRange
                ? '支援 HTTP 206 多線程斷點續傳'
                : '伺服器僅支援單線程串流'}
            </span>
            <span>·</span>
            <span>分類：{categoryLabel(probeInfo.category)}</span>
          </div>
          {isZipPreviewCandidate && probeInfo.supportsRange && inTauri && (
            <button
              type="button"
              className="btn"
              style={{ height: '24px', fontSize: '11px', padding: '0 8px', flexShrink: 0 }}
              onClick={() =>
                openArchivePreview({
                  mode: 'remote',
                  url: trimmedUrl,
                  headers: buildRequestHeaders({ cookie, referer, userAgent, extraHeaders }),
                  filename: filename.trim() || probeInfo.filename,
                })
              }
            >
              <Archive size={11} /> 遠端 EOCD 預覽安全檢查
            </button>
          )}
        </div>
      )}

      {probeError && (
        <div className="alert-banner warning">
          <AlertTriangle size={14} style={{ flexShrink: 0, marginTop: '2px' }} />
          <span>探測提醒：{probeError}（仍可強制建立任務並由引擎自動重試）</span>
        </div>
      )}

      {gdriveFolderLoading && (
        <div className="alert-banner info" style={{ gap: '8px', alignItems: 'center' }}>
          <Loader2 size={14} />
          <span>正在展開 Google Drive 資料夾檔案清單...</span>
        </div>
      )}

      {gdriveFolderError && (
        <div className="alert-banner warning">
          <AlertTriangle size={14} style={{ flexShrink: 0, marginTop: '2px' }} />
          <span>無法展開資料夾內容：{gdriveFolderError}</span>
        </div>
      )}

      {gdriveFolderResult && (
        <div className="panel-box" style={{ display: 'flex', flexDirection: 'column', gap: '8px', padding: '10px 12px' }}>
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
            <div style={{ fontSize: '12.5px', fontWeight: 600 }}>
              📁 資料夾「{gdriveFolderResult.folderName}」共 {gdriveFolderResult.files.length} 個檔案
              <span style={{ marginLeft: '6px', fontSize: '11px', color: 'var(--text-muted)', fontWeight: 400 }}>
                ({gdriveFolderResult.usedApi ? 'Drive API 模式' : '公開連結模式'})
              </span>
            </div>
            <button
              type="button"
              className="btn"
              style={{ height: '24px', padding: '0 8px', fontSize: '11px' }}
              onClick={() =>
                setGdriveSelectedIds(
                  gdriveSelectedIds.length === gdriveFolderResult.files.length
                    ? []
                    : gdriveFolderResult.files.map((f) => f.id),
                )
              }
            >
              {gdriveSelectedIds.length === gdriveFolderResult.files.length ? '取消全選' : '全部選取'}
            </button>
          </div>
          <div style={{ maxHeight: '160px', overflowY: 'auto', display: 'flex', flexDirection: 'column', gap: '4px' }}>
            {gdriveFolderResult.files.map((f) => {
              const checked = gdriveSelectedIds.includes(f.id);
              return (
                <label
                  key={f.id}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: '8px',
                    fontSize: '11.5px',
                    cursor: 'pointer',
                    padding: '3px 4px',
                    borderRadius: '5px',
                  }}
                >
                  <span style={{ display: 'flex', alignItems: 'center', gap: '6px', minWidth: 0 }}>
                    <input
                      type="checkbox"
                      checked={checked}
                      onChange={() =>
                        setGdriveSelectedIds((prev) =>
                          prev.includes(f.id) ? prev.filter((x) => x !== f.id) : [...prev, f.id],
                        )
                      }
                    />
                    <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      {f.subpath ? `${f.subpath}/${f.name}` : f.name}
                    </span>
                  </span>
                  <span className="num-tabular" style={{ color: 'var(--text-muted)', flexShrink: 0 }}>
                    {f.size > 0 ? formatBytes(f.size) : '未知大小'}
                  </span>
                </label>
              );
            })}
          </div>
        </div>
      )}

      <div className="form-row-2">
        <div className="form-field">
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '8px' }}>
            <label style={{ margin: 0 }}>儲存檔名 (自動過濾 Windows 非法字元)</label>
            <button
              type="button"
              className="btn btn-ghost"
              style={{ height: '22px', padding: '0 8px', fontSize: '11px' }}
              disabled={cleaningFilename || (!filename.trim() && !probeInfo?.filename && !trimmedUrl)}
              onClick={() => void handleCleanFilename()}
              title="移除站點前綴、廣告字樣並建議分類"
            >
              {cleaningFilename ? (
                <Loader2 size={11} className="spin" />
              ) : (
                <Wand2 size={11} />
              )}
              智慧整理檔名
            </button>
          </div>
          <input
            type="text"
            placeholder="留空將自動依伺服器標頭命名"
            value={filename}
            onChange={(e) => {
              setFilename(e.target.value);
              if (cleanResult) setCleanResult(null);
            }}
            className="input-control"
          />
          {cleanError && (
            <span style={{ fontSize: '11px', color: 'var(--danger)' }}>{cleanError}</span>
          )}
          {cleanResult && (
            <div
              className="alert-banner"
              style={{
                padding: '6px 10px',
                fontSize: '11.5px',
                display: 'flex',
                flexDirection: 'column',
                gap: '5px',
                marginTop: '4px',
              }}
            >
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '8px' }}>
                <span className="mono" style={{ fontWeight: 600, wordBreak: 'break-all' }}>
                  建議：{cleanResult.suggestedFilename}
                </span>
                <span className="badge badge-accent" style={{ flexShrink: 0 }}>
                  {cleanResult.usedAi ? 'AI' : '規則'} · {categoryLabel(cleanResult.suggestedCategory)}
                </span>
              </div>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '8px' }}>
                <span style={{ fontSize: '11px', color: 'var(--text-secondary)' }}>
                  {cleanResult.reason}
                </span>
                <div style={{ display: 'flex', gap: '6px', flexShrink: 0 }}>
                  <button
                    type="button"
                    className="btn btn-primary"
                    style={{ height: '22px', padding: '0 8px', fontSize: '11px' }}
                    onClick={() => {
                      setFilename(cleanResult.suggestedFilename);
                      setCategory(cleanResult.suggestedCategory);
                      setCleanResult(null);
                    }}
                  >
                    套用檔名與分類
                  </button>
                  <button
                    type="button"
                    className="btn btn-ghost"
                    style={{ height: '22px', padding: '0 6px', fontSize: '11px' }}
                    onClick={() => setCleanResult(null)}
                  >
                    略過
                  </button>
                </div>
              </div>
            </div>
          )}
        </div>
        <div className="form-field">
          <label>檔案自動歸檔分類</label>
          <select
            value={category}
            onChange={(e) => setCategory(e.target.value as Category)}
            className="select-control"
          >
            <option value="archive">壓縮檔案 (Compressed)</option>
            <option value="video">影音串流 (Videos)</option>
            <option value="application">應用程式 (Programs)</option>
            <option value="diskImage">系統映像 (DiskImages)</option>
            <option value="document">文件書籍 (Documents)</option>
            <option value="audio">音樂音訊 (Music)</option>
            <option value="other">一般檔案 (General)</option>
          </select>
        </div>
      </div>

      <div className="form-field">
        <label>儲存目錄</label>
        <div style={{ display: 'flex', gap: '8px' }}>
          <input
            type="text"
            value={saveDir}
            onChange={(e) => setSaveDir(e.target.value)}
            className="input-control mono"
          />
          {inTauri && (
            <button type="button" className="btn" onClick={() => void onPickSaveDir()}>
              <FolderOpen size={14} /> 瀏覽...
            </button>
          )}
        </div>
      </div>

      <button
        type="button"
        className="btn"
        style={{ justifyContent: 'space-between', width: '100%' }}
        onClick={() => setShowAdvanced((v) => !v)}
      >
        <span>
          進階設定：1～64 多線程併發數、Cookie / Referer / 自訂標頭、雜湊校驗
          {extraHeaderEntries.length > 0 ? `（含 ${extraHeaderEntries.length} 組自訂標頭）` : ''}
        </span>
        {showAdvanced ? <ChevronUp size={15} /> : <ChevronDown size={15} />}
      </button>

      {showAdvanced && (
        <div
          style={{
            display: 'flex',
            flexDirection: 'column',
            gap: '11px',
            padding: '12px',
            borderRadius: '8px',
            background: 'var(--bg-sidebar)',
            border: '1px solid var(--border-subtle)',
          }}
        >
          <div className="form-field">
            <label>
              <span>單任務最大線程數 (1 ～ 64)</span>
              <span className="num-tabular" style={{ color: 'var(--accent-text)' }}>
                {maxConnections} 線程
              </span>
            </label>
            <input
              type="range"
              min={1}
              max={64}
              value={maxConnections}
              onChange={(e) => setMaxConnections(Number(e.target.value))}
              className="range-slider"
            />
            {directSafetyAdvice && (
              <div
                className="alert-banner warning"
                style={{ marginTop: '6px', justifyContent: 'space-between', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}
              >
                <span style={{ fontSize: '11.5px', flex: 1, minWidth: '220px' }}>
                  🛡️ {directSafetyAdvice.text}
                </span>
                <div style={{ display: 'flex', gap: '6px', flexShrink: 0 }}>
                  <button
                    type="button"
                    className="btn btn-primary"
                    style={{ height: '24px', fontSize: '11px', padding: '0 8px' }}
                    onClick={() => setMaxConnections(directSafetyAdvice.threads)}
                  >
                    套用建議 {directSafetyAdvice.threads} 線程
                  </button>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '24px', fontSize: '11px', padding: '0 8px' }}
                    onClick={onOpenCloudSafety}
                  >
                    安全規則
                  </button>
                </div>
              </div>
            )}
          </div>

          <div className="form-row-2">
            <div className="form-field">
              <label>單任務限速 (MB/s，0 = 不限速)</label>
              <input
                type="number"
                min={0}
                step={0.5}
                value={speedLimitMb}
                onChange={(e) => setSpeedLimitMb(Math.max(0, Number(e.target.value)))}
                className="input-control num-tabular"
              />
            </div>
            <div className="form-field">
              <label>預期雜湊校驗碼 (SHA-256 或 md5:...，選填)</label>
              <input
                type="text"
                placeholder="64 位元 SHA-256 或 md5:<32位元雜湊>"
                value={expectedSha256}
                onChange={(e) => setExpectedSha256(e.target.value)}
                className="input-control mono"
              />
            </div>
          </div>

          <div className="form-row-2">
            <div className="form-field">
              <label>Referer (防盜連來源網址)</label>
              <input
                type="text"
                placeholder="https://source-site.com/"
                value={referer}
                onChange={(e) => setReferer(e.target.value)}
                className="input-control mono"
              />
            </div>
            <div className="form-field">
              <label>Cookie (登入態授權標頭)</label>
              <input
                type="text"
                placeholder="session_id=..."
                value={cookie}
                onChange={(e) => setCookie(e.target.value)}
                className="input-control mono"
              />
            </div>
          </div>

          <div className="form-field">
            <label>自訂 User-Agent (選填)</label>
            <input
              type="text"
              placeholder="預設模擬最新 Edge / Chrome"
              value={userAgent}
              onChange={(e) => setUserAgent(e.target.value)}
              className="input-control mono"
            />
          </div>

          {/* Extra Custom Headers parsed from cURL/IWR or added manually */}
          <div className="form-field">
            <label>額外自訂 HTTP 標頭 (例如 Authorization / X-Token)</label>
            {extraHeaderEntries.length > 0 && (
              <div style={{ display: 'grid', gap: '4px', marginBottom: '4px' }}>
                {extraHeaderEntries.map(([k, v]) => (
                  <div
                    key={k}
                    style={{
                      display: 'grid',
                      gridTemplateColumns: '0.8fr 1.2fr 28px',
                      gap: '6px',
                      alignItems: 'center',
                    }}
                  >
                    <input
                      type="text"
                      className="input-control mono"
                      style={{ minHeight: '28px', padding: '3px 7px', fontSize: '11.5px' }}
                      value={k}
                      readOnly
                    />
                    <input
                      type="text"
                      className="input-control mono"
                      style={{ minHeight: '28px', padding: '3px 7px', fontSize: '11.5px' }}
                      value={v}
                      onChange={(e) => setExtraHeaders({ ...extraHeaders, [k]: e.target.value })}
                    />
                    <button
                      type="button"
                      className="btn btn-icon btn-danger-soft"
                      style={{ width: '28px', height: '28px' }}
                      onClick={() => {
                        const next = { ...extraHeaders };
                        delete next[k];
                        setExtraHeaders(next);
                      }}
                    >
                      <Trash2 size={12} />
                    </button>
                  </div>
                ))}
              </div>
            )}
            <div style={{ display: 'grid', gridTemplateColumns: '0.8fr 1.2fr auto', gap: '6px' }}>
              <input
                type="text"
                className="input-control mono"
                style={{ minHeight: '28px', padding: '3px 7px', fontSize: '11.5px' }}
                placeholder="Header Name (如 Authorization)"
                value={newHeaderKey}
                onChange={(e) => setNewHeaderKey(e.target.value)}
              />
              <input
                type="text"
                className="input-control mono"
                style={{ minHeight: '28px', padding: '3px 7px', fontSize: '11.5px' }}
                placeholder="Header Value (如 Bearer ...)"
                value={newHeaderVal}
                onChange={(e) => setNewHeaderVal(e.target.value)}
              />
              <button
                type="button"
                className="btn"
                style={{ height: '28px', fontSize: '11.5px' }}
                disabled={!newHeaderKey.trim()}
                onClick={() => {
                  const key = newHeaderKey.trim();
                  if (!key) return;
                  setExtraHeaders({ ...extraHeaders, [key]: newHeaderVal });
                  setNewHeaderKey('');
                  setNewHeaderVal('');
                }}
              >
                加入標頭
              </button>
            </div>
          </div>

          <div
            style={{
              paddingTop: '8px',
              borderTop: '1px solid var(--border-subtle)',
              display: 'flex',
              flexDirection: 'column',
              gap: '10px',
            }}
          >
            <div className="form-row-2">
              <div className="form-field">
                <label style={{ display: 'flex', alignItems: 'center', gap: '5px' }}>
                  <Globe size={12} /> 單任務 Proxy 覆寫 (v0.7.0)
                </label>
                <select
                  className="select-control"
                  value={
                    proxyOverride === '' || proxyOverride === 'direct' || proxyOverride === 'system'
                      ? proxyOverride
                      : '__custom__'
                  }
                  onChange={(e) => {
                    const val = e.target.value;
                    if (val === '__custom__') {
                      if (!proxyOverride || proxyOverride === 'direct' || proxyOverride === 'system') {
                        setProxyOverride('http://127.0.0.1:7890');
                      }
                    } else {
                      setProxyOverride(val);
                    }
                  }}
                >
                  <option value="">自動 (套用網域代理規則 / 全域預設)</option>
                  <option value="direct">direct (強制直連，略過系統代理)</option>
                  <option value="system">system (使用作業系統代理)</option>
                  <option value="__custom__">自訂 HTTP / SOCKS5 代理位址…</option>
                </select>
              </div>
              <div className="form-field">
                <label>自訂代理位址 (選填)</label>
                <input
                  type="text"
                  className="input-control mono"
                  placeholder="http://127.0.0.1:7890 或 socks5://127.0.0.1:1080"
                  value={proxyOverride}
                  onChange={(e) => setProxyOverride(e.target.value)}
                />
              </div>
            </div>

            <div className="form-field">
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '8px' }}>
                <label style={{ margin: 0, display: 'flex', alignItems: 'center', gap: '5px' }}>
                  <GitBranch size={12} /> 備援鏡像來源 Mirror URLs (每行一個 URL，啟動多源分段加速)
                </label>
                <button
                  type="button"
                  className="btn"
                  style={{ height: '24px', padding: '0 10px', fontSize: '11.5px' }}
                  disabled={probingMirrors}
                  onClick={() => void handleProbeMirrors()}
                >
                  {probingMirrors ? (
                    <Loader2 size={12} className="spin" />
                  ) : (
                    <Sparkles size={12} />
                  )}
                  一致性探測
                </button>
              </div>
              <textarea
                rows={2}
                className="textarea-control mono"
                style={{ fontSize: '11.5px' }}
                placeholder={'https://mirror1.example.com/file.bin\nhttps://mirror2.example.com/file.bin'}
                value={mirrorUrlsText}
                onChange={(e) => {
                  setMirrorUrlsText(e.target.value);
                  setMirrorProbeResult(null);
                }}
              />
              {mirrorProbeError && (
                <span style={{ fontSize: '11.5px', color: 'var(--danger)' }}>
                  {mirrorProbeError}
                </span>
              )}
              {mirrorProbeResult && (
                <div
                  className="panel-box"
                  style={{ padding: '8px 10px', fontSize: '11.5px', display: 'flex', flexDirection: 'column', gap: '6px' }}
                >
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                    <strong>
                      主來源：{mirrorProbeResult.primary.totalBytes != null
                        ? formatBytes(mirrorProbeResult.primary.totalBytes)
                        : '未知大小'}
                      {mirrorProbeResult.primary.supportsRange ? ' · 支援 Range' : ' · 不支援 Range'}
                    </strong>
                    {(() => {
                      const allMatch =
                        mirrorProbeResult.mirrors.length > 0 &&
                        mirrorProbeResult.mirrors.every((m) => m.reachable && m.matchesPrimary);
                      return (
                        <span className={`badge ${allMatch ? 'badge-success' : 'badge-warning'}`}>
                          {allMatch ? '全部鏡像一致' : '部分鏡像不可達或不一致'}
                        </span>
                      );
                    })()}
                  </div>
                  <div style={{ display: 'flex', flexDirection: 'column', gap: '4px' }}>
                    {mirrorProbeResult.mirrors.map((m, idx) => (
                      <div
                        key={`${m.url}-${idx}`}
                        style={{
                          display: 'flex',
                          justifyContent: 'space-between',
                          alignItems: 'center',
                          gap: '8px',
                          fontSize: '11px',
                          padding: '3px 6px',
                          borderRadius: '6px',
                          background: 'var(--bg-elevated)',
                        }}
                      >
                        <span className="mono" style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                          {m.domain || m.url}
                        </span>
                        <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexShrink: 0 }}>
                          <span className="num-tabular" style={{ color: 'var(--text-tertiary)' }}>
                            {m.latencyMs}ms
                          </span>
                          {m.reachable ? (
                            <span className={`badge ${m.matchesPrimary ? 'badge-success' : 'badge-danger'}`}>
                              {m.matchesPrimary ? '一致' : '不一致'}
                            </span>
                          ) : (
                            <span className="badge badge-danger" title={m.error ?? undefined}>
                              離線
                            </span>
                          )}
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </div>
          </div>

          <div style={{ display: 'flex', gap: '18px', flexWrap: 'wrap' }}>
            <label style={{ display: 'flex', alignItems: 'center', gap: '6px', cursor: 'pointer', fontSize: '12px' }}>
              <input
                type="checkbox"
                checked={forceMax}
                onChange={(e) => setForceMax(e.target.checked)}
              />
              強制開滿設定線程數 (忽略檔案大小智慧配額)
            </label>
            <label style={{ display: 'flex', alignItems: 'center', gap: '6px', cursor: 'pointer', fontSize: '12px' }}>
              <input
                type="checkbox"
                checked={startImmediately}
                onChange={(e) => setStartImmediately(e.target.checked)}
              />
              加入後立即啟動下載
            </label>
          </div>
        </div>
      )}

      <AutoUploadSelector state={autoUploadState} onChange={onAutoUploadChange} />
    </>
  );
};
