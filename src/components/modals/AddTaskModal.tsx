import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Download,
  FolderOpen,
  Globe,
  Layers,
  Loader2,
  Music,
  Plus,
  RefreshCw,
  Search,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Video,
  X,
  Zap,
} from 'lucide-react';
import { fluxClient, getLabStreamUrl, isMediaPlatformUrl, isTauriRuntime } from '../../ipc/client';
import { CloudFolderPicker } from '../common/CloudFolderPicker';
import type {
  AutoUploadTarget,
  Category,
  GdriveFolderExpandResult,
  MediaFormatOption,
  MediaInstallProgress,
  MediaProbeResult,
  ProbeResult,
  SiteGrabResult,
  WebDavProfile,
} from '../../ipc/types';

function isGdriveFolderUrl(raw: string): boolean {
  return /^https?:\/\/drive\.google\.com\/drive(?:\/u\/\d+)?\/folders\/[A-Za-z0-9_-]{10,}/i.test(
    raw.trim(),
  );
}
import { useDownloadStore } from '../../stores/useDownloadStore';
import { categoryLabel, formatBytes, statusLabel } from '../../utils/format';
import { detectLinkSource } from '../../utils/linkDetector';

function parseCurlCommand(raw: string): {
  url: string;
  cookie?: string;
  referer?: string;
  userAgent?: string;
} | null {
  const trimmed = raw.trim();
  if (!/^curl(\.exe)?\s+/i.test(trimmed)) return null;
  const urlMatch = trimmed.match(/['"]?(https?:\/\/[^\s'"]+)['"]?/i);
  if (!urlMatch) return null;

  const result: { url: string; cookie?: string; referer?: string; userAgent?: string } = {
    url: urlMatch[1],
  };

  const headerRegex = /(?:-H|--header)\s+(['"])(.*?)\1/gi;
  let m: RegExpExecArray | null;
  while ((m = headerRegex.exec(trimmed)) !== null) {
    const headerLine = m[2];
    const colonIdx = headerLine.indexOf(':');
    if (colonIdx <= 0) continue;
    const key = headerLine.slice(0, colonIdx).trim().toLowerCase();
    const val = headerLine.slice(colonIdx + 1).trim();
    if (key === 'cookie') result.cookie = val;
    else if (key === 'referer') result.referer = val;
    else if (key === 'user-agent') result.userAgent = val;
  }

  const bMatch = trimmed.match(/(?:-b|--cookie)\s+(['"])(.*?)\1/i);
  if (bMatch && !result.cookie) result.cookie = bMatch[2];
  const aMatch = trimmed.match(/(?:-A|--user-agent)\s+(['"])(.*?)\1/i);
  if (aMatch && !result.userAgent) result.userAgent = aMatch[2];
  const eMatch = trimmed.match(/(?:-e|--referer)\s+(['"])(.*?)\1/i);
  if (eMatch && !result.referer) result.referer = eMatch[2];

  return result;
}

function expandBatchLines(rawText: string): string[] {
  const out: string[] = [];
  const lines = rawText
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l.startsWith('http://') || l.startsWith('https://'));

  for (const line of lines) {
    const match = line.match(/^(.*)\[(\d+)-(\d+)\](.*)$/);
    if (!match) {
      out.push(line);
      continue;
    }
    const [, prefix, startStr, endStr, suffix] = match;
    const startNum = parseInt(startStr, 10);
    const endNum = parseInt(endStr, 10);
    const padLen = Math.max(startStr.length, endStr.length);
    if (Number.isNaN(startNum) || Number.isNaN(endNum) || endNum < startNum || endNum - startNum > 200) {
      out.push(line);
      continue;
    }
    for (let i = startNum; i <= endNum; i++) {
      out.push(`${prefix}${String(i).padStart(padLen, '0')}${suffix}`);
    }
  }
  return Array.from(new Set(out));
}

function formatDuration(secs: number | null): string {
  if (!secs || secs <= 0) return '未知片長';
  const h = Math.floor(secs / 3600);
  const m = Math.floor((secs % 3600) / 60);
  const s = secs % 60;
  if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
  return `${m}:${String(s).padStart(2, '0')}`;
}

export const AddTaskModal: React.FC = () => {
  const open = useDownloadStore((s) => s.addModalOpen);
  const initialTab = useDownloadStore((s) => s.addModalInitialTab);
  const presetUrl = useDownloadStore((s) => s.addModalPresetUrl);
  const presetTitle = useDownloadStore((s) => s.addModalPresetTitle);
  const presetHeaders = useDownloadStore((s) => s.addModalPresetHeaders);
  const settings = useDownloadStore((s) => s.settings);
  const tasks = useDownloadStore((s) => s.tasks);
  const mediaTools = useDownloadStore((s) => s.mediaTools);
  const installingMediaTools = useDownloadStore((s) => s.installingMediaTools);
  const installMediaTools = useDownloadStore((s) => s.installMediaTools);
  const refreshMediaTools = useDownloadStore((s) => s.refreshMediaTools);
  const closeAddModal = useDownloadStore((s) => s.closeAddModal);
  const openBtModal = useDownloadStore((s) => s.openBtModal);
  const selectInspectedTask = useDownloadStore((s) => s.selectInspectedTask);
  const setCloudSafetyOpen = useDownloadStore((s) => s.setCloudSafetyOpen);
  const addTask = useDownloadStore((s) => s.addTask);
  const batchAddTasks = useDownloadStore((s) => s.batchAddTasks);
  const addMediaTask = useDownloadStore((s) => s.addMediaTask);

  const [tab, setTab] = useState<'direct' | 'media' | 'batch' | 'grabber'>('direct');

  // Direct tab state
  const [url, setUrl] = useState('');
  const [filename, setFilename] = useState('');
  const [saveDir, setSaveDir] = useState('');
  const [category, setCategory] = useState<Category>('other');
  const [maxConnections, setMaxConnections] = useState<number>(16);
  const [forceMax, setForceMax] = useState<boolean>(false);
  const [speedLimitMb, setSpeedLimitMb] = useState<number>(0);
  const [cookie, setCookie] = useState('');
  const [referer, setReferer] = useState('');
  const [userAgent, setUserAgent] = useState('');
  const [expectedSha256, setExpectedSha256] = useState('');
  const [startImmediately, setStartImmediately] = useState(true);
  const [showAdvanced, setShowAdvanced] = useState(false);
  const [autoUploadKind, setAutoUploadKind] = useState<'inherit' | 'none' | 'webdav' | 'gdrive' | 'smb'>('inherit');
  const [autoUploadProfileId, setAutoUploadProfileId] = useState('');
  const [autoUploadRemoteDir, setAutoUploadRemoteDir] = useState('');
  const [autoUploadSmbPath, setAutoUploadSmbPath] = useState('');
  const [autoUploadSmbProfileId, setAutoUploadSmbProfileId] = useState('');
  const [webdavProfiles, setWebdavProfiles] = useState<WebDavProfile[]>([]);
  const smbProfiles = settings?.smbProfiles ?? [];

  useEffect(() => {
    if (open && isTauriRuntime()) {
      void fluxClient
        .webdavListProfiles()
        .then((list) => {
          setWebdavProfiles(list);
          if (list.length > 0 && !autoUploadProfileId) {
            setAutoUploadProfileId(list[0].id);
          }
        })
        .catch(() => {});
    }
  }, [open, autoUploadProfileId]);

  const buildAutoUploadOverride = (): AutoUploadTarget | undefined => {
    if (autoUploadKind === 'inherit') return undefined;
    if (autoUploadKind === 'none') return { kind: 'none' };
    return {
      kind: autoUploadKind,
      profileId:
        autoUploadKind === 'webdav'
          ? autoUploadProfileId.trim()
          : autoUploadKind === 'smb'
            ? autoUploadSmbProfileId.trim()
            : '',
      remoteDir:
        autoUploadKind === 'webdav' || autoUploadKind === 'gdrive'
          ? autoUploadRemoteDir.trim()
          : '',
      smbPath: autoUploadKind === 'smb' ? autoUploadSmbPath.trim() : '',
    };
  };

  const renderAutoUploadSelector = () => (
    <div className="panel-box" style={{ padding: '10px 12px', display: 'grid', gap: '8px' }}>
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
        <label style={{ fontSize: '12px', fontWeight: 600, margin: 0 }}>
          完成後自動備份至...（保留本機檔案）
        </label>
        <select
          className="select-control"
          style={{ width: 'auto', minWidth: '220px', fontSize: '12.5px' }}
          value={autoUploadKind}
          onChange={(e) =>
            setAutoUploadKind(e.target.value as 'inherit' | 'none' | 'webdav' | 'gdrive' | 'smb')
          }
        >
          <option value="inherit">依全域/路由設定</option>
          <option value="none">此任務不自動備份</option>
          <option value="webdav">WebDAV / Rclone Google Drive</option>
          <option value="gdrive">Google Drive API</option>
          <option value="smb">SMB 網路芳鄰 (\\NAS\...)</option>
        </select>
      </div>
      {autoUploadKind === 'webdav' && (
        <div style={{ display: 'grid', gap: '8px' }}>
          <div className="form-row-2">
            <select
              className="select-control"
              value={autoUploadProfileId}
              onChange={(e) => setAutoUploadProfileId(e.target.value)}
            >
              <option value="">-- 選擇 WebDAV / Rclone 設定檔 --</option>
              {webdavProfiles.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name} ({p.id})
                </option>
              ))}
            </select>
            <input
              type="text"
              className="input-control mono"
              placeholder="遠端目錄，例如 /FluxGetBackup"
              value={autoUploadRemoteDir}
              onChange={(e) => setAutoUploadRemoteDir(e.target.value)}
            />
          </div>
          {autoUploadProfileId && (
            <CloudFolderPicker
              targetKey={`webdav:${autoUploadProfileId}`}
              value={autoUploadRemoteDir}
              onSelect={setAutoUploadRemoteDir}
            />
          )}
        </div>
      )}
      {autoUploadKind === 'gdrive' && (
        <div style={{ display: 'grid', gap: '8px' }}>
          <input
            type="text"
            className="input-control mono"
            placeholder="Google Drive 資料夾 ID（選填，留空傳至根目錄）"
            value={autoUploadRemoteDir}
            onChange={(e) => setAutoUploadRemoteDir(e.target.value)}
          />
          <CloudFolderPicker
            targetKey="gdrive"
            value={autoUploadRemoteDir}
            onSelect={setAutoUploadRemoteDir}
          />
        </div>
      )}
      {autoUploadKind === 'smb' && (
        <div style={{ display: 'grid', gap: '8px' }}>
          <div className="form-row-2">
            <select
              className="select-control"
              value={autoUploadSmbProfileId}
              onChange={(e) => setAutoUploadSmbProfileId(e.target.value)}
            >
              <option value="">-- 手動輸入完整路徑 --</option>
              {smbProfiles.map((p) => (
                <option key={p.id} value={p.id}>
                  SMB ({p.name}) · {p.path}
                </option>
              ))}
            </select>
            <input
              type="text"
              className="input-control mono"
              placeholder={autoUploadSmbProfileId ? '選填子資料夾，例如 Movies' : '\\\\192.168.1.10\\Backup 或 Z:\\Backup'}
              value={autoUploadSmbPath}
              onChange={(e) => setAutoUploadSmbPath(e.target.value)}
            />
          </div>
          {autoUploadSmbProfileId && (
            <CloudFolderPicker
              targetKey={`smb:${autoUploadSmbProfileId}`}
              value={autoUploadSmbPath}
              onSelect={setAutoUploadSmbPath}
            />
          )}
        </div>
      )}
    </div>
  );

  const [probing, setProbing] = useState(false);
  const [probeInfo, setProbeInfo] = useState<ProbeResult | null>(null);
  const [probeError, setProbeError] = useState<string | null>(null);
  const [gdriveFolderLoading, setGdriveFolderLoading] = useState(false);
  const [gdriveFolderResult, setGdriveFolderResult] = useState<GdriveFolderExpandResult | null>(null);
  const [gdriveFolderError, setGdriveFolderError] = useState<string | null>(null);
  const [gdriveSelectedIds, setGdriveSelectedIds] = useState<string[]>([]);

  // Media tab state
  const [mediaUrl, setMediaUrl] = useState('');
  const [mediaTitle, setMediaTitle] = useState('');
  const [mediaProbing, setMediaProbing] = useState(false);
  const [mediaResult, setMediaResult] = useState<MediaProbeResult | null>(null);
  const [mediaError, setMediaError] = useState<string | null>(null);
  const [selectedFormatId, setSelectedFormatId] = useState<string>('best-auto');
  const [selectedPlaylistUrls, setSelectedPlaylistUrls] = useState<string[]>([]);
  const [embedSubtitles, setEmbedSubtitles] = useState<boolean>(false);
  const [mediaInstallError, setMediaInstallError] = useState<string | null>(null);
  const [installProgress, setInstallProgress] = useState<MediaInstallProgress | null>(null);

  // Batch tab state
  const [batchText, setBatchText] = useState('');
  const [batchThreads, setBatchThreads] = useState<number>(16);

  // Site Grabber tab state (#02)
  const [grabUrl, setGrabUrl] = useState('');
  const [grabPassword, setGrabPassword] = useState('');
  const [grabMaxDepth, setGrabMaxDepth] = useState<number>(1);
  const [grabLoading, setGrabLoading] = useState(false);
  const [grabResult, setGrabResult] = useState<SiteGrabResult | null>(null);
  const [grabError, setGrabError] = useState<string | null>(null);
  const [grabGroupFilter, setGrabGroupFilter] = useState<string>('all');
  const [grabSelectedExts, setGrabSelectedExts] = useState<string[]>([]);
  const [grabSearchText, setGrabSearchText] = useState('');
  const [grabSelectedUrls, setGrabSelectedUrls] = useState<string[]>([]);

  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);

  const inTauri = isTauriRuntime();
  const autoProbedRef = useRef<string>('');

  useEffect(() => {
    if (!open) return;
    const detectedMedia = presetUrl ? isMediaPlatformUrl(presetUrl) : false;
    const targetTab = initialTab === 'media' || detectedMedia ? 'media' : initialTab;
    setTab(targetTab);
    setUrl(targetTab === 'direct' ? presetUrl || '' : '');
    setMediaUrl(targetTab === 'media' ? presetUrl || '' : '');
    setMediaTitle(presetTitle || '');
    setFilename('');
    setSaveDir(settings?.defaultSaveDir ?? '');
    setMaxConnections(settings?.defaultMaxConnections ?? 16);
    setBatchThreads(settings?.defaultMaxConnections ?? 16);
    setForceMax(false);
    setSpeedLimitMb(0);
    setCookie(presetHeaders?.['Cookie'] || presetHeaders?.['cookie'] || '');
    setReferer(presetHeaders?.['Referer'] || presetHeaders?.['referer'] || '');
    setUserAgent(presetHeaders?.['User-Agent'] || presetHeaders?.['user-agent'] || '');
    setExpectedSha256('');
    setStartImmediately(true);
    setProbeInfo(null);
    setProbeError(null);
    setGdriveFolderLoading(false);
    setGdriveFolderResult(null);
    setGdriveFolderError(null);
    setGdriveSelectedIds([]);
    setMediaResult(null);
    setMediaError(null);
    setMediaInstallError(null);
    setSubmitError(null);
    setBatchText('');
    setGrabUrl('');
    setGrabResult(null);
    setGrabError(null);
    setGrabGroupFilter('all');
    setGrabSelectedUrls([]);
    void refreshMediaTools().catch(() => {});
  }, [
    open,
    initialTab,
    presetUrl,
    presetTitle,
    presetHeaders,
    settings?.defaultSaveDir,
    settings?.defaultMaxConnections,
    refreshMediaTools,
  ]);

  // Auto probe direct URL + auto-expand Google Drive folder URLs
  useEffect(() => {
    if (!open || tab !== 'direct') return;
    const trimmed = url.trim();
    if (!trimmed.startsWith('http://') && !trimmed.startsWith('https://')) {
      setProbeInfo(null);
      setProbeError(null);
      setGdriveFolderResult(null);
      setGdriveFolderError(null);
      return;
    }

    let cancelled = false;
    const isFolder = isGdriveFolderUrl(trimmed);
    const timer = window.setTimeout(async () => {
      setProbing(true);
      setProbeError(null);
      if (isFolder) {
        setGdriveFolderLoading(true);
        setGdriveFolderError(null);
        setGdriveFolderResult(null);
      } else {
        setGdriveFolderResult(null);
        setGdriveFolderError(null);
      }
      try {
        const headers: Record<string, string> = {};
        if (cookie.trim()) headers['Cookie'] = cookie.trim();
        if (referer.trim()) headers['Referer'] = referer.trim();
        if (userAgent.trim()) headers['User-Agent'] = userAgent.trim();

        const res = await fluxClient.probeUrl({ url: trimmed, headers });
        if (cancelled) return;
        setProbeInfo(res);
        setFilename((prev) => (prev.trim() === '' ? res.filename : prev));
        setCategory(res.category);

        if (isFolder) {
          try {
            const expanded = await fluxClient.gdriveExpandFolder(trimmed);
            if (cancelled) return;
            setGdriveFolderResult(expanded);
            setGdriveSelectedIds(expanded.files.map((f) => f.id));
          } catch (gErr) {
            if (cancelled) return;
            setGdriveFolderError(gErr instanceof Error ? gErr.message : String(gErr));
          } finally {
            if (!cancelled) setGdriveFolderLoading(false);
          }
        }
      } catch (err) {
        if (cancelled) return;
        setProbeInfo(null);
        setProbeError(err instanceof Error ? err.message : String(err));
        if (isFolder) setGdriveFolderLoading(false);
      } finally {
        if (!cancelled) setProbing(false);
      }
    }, 380);

    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [url, cookie, referer, userAgent, open, tab]);

  const handleProbeMedia = async (targetUrl?: string) => {
    const u = (targetUrl ?? mediaUrl).trim();
    if (!u.startsWith('http://') && !u.startsWith('https://')) return;
    setMediaProbing(true);
    setMediaError(null);
    setMediaResult(null);
    try {
      const headers: Record<string, string> = {};
      if (cookie.trim()) headers['Cookie'] = cookie.trim();
      if (referer.trim()) headers['Referer'] = referer.trim();
      if (userAgent.trim()) headers['User-Agent'] = userAgent.trim();
      const res = await fluxClient.probeMedia(u, headers);
      setMediaResult(res);
      setMediaTitle(res.title || '');
      setSelectedPlaylistUrls((res.playlistItems ?? []).map((item) => item.url));
      if (res.formats.length > 0) {
        setSelectedFormatId(res.formats[0].formatId);
      }
    } catch (err) {
      setMediaError(err instanceof Error ? err.message : String(err));
    } finally {
      setMediaProbing(false);
    }
  };

  // Auto-probe once only for externally preset media URLs (never while the user is typing)
  useEffect(() => {
    if (!open) {
      autoProbedRef.current = '';
      return;
    }
    if (
      tab === 'media' &&
      presetUrl &&
      mediaUrl === presetUrl &&
      autoProbedRef.current !== presetUrl &&
      mediaTools?.ytDlpInstalled
    ) {
      autoProbedRef.current = presetUrl;
      void handleProbeMedia(presetUrl);
    }
  }, [open, tab, mediaUrl, presetUrl, mediaTools?.ytDlpInstalled]);

  const expandedBatchUrls = useMemo(() => expandBatchLines(batchText), [batchText]);

  const grabExtCounts = useMemo(() => {
    const map = new Map<string, number>();
    for (const it of grabResult?.items ?? []) {
      map.set(it.ext, (map.get(it.ext) ?? 0) + 1);
    }
    return Array.from(map.entries()).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  }, [grabResult]);

  const filteredGrabItems = useMemo(() => {
    if (!grabResult) return [];
    const q = grabSearchText.trim().toLowerCase();
    return grabResult.items.filter((it) => {
      if (grabGroupFilter !== 'all' && it.group !== grabGroupFilter) return false;
      if (grabSelectedExts.length > 0 && !grabSelectedExts.includes(it.ext)) return false;
      if (
        q &&
        !it.filename.toLowerCase().includes(q) &&
        !(it.sourcePath ?? '').toLowerCase().includes(q) &&
        !it.url.toLowerCase().includes(q)
      ) {
        return false;
      }
      return true;
    });
  }, [grabResult, grabGroupFilter, grabSelectedExts, grabSearchText]);

  const directSafetyAdvice = useMemo(() => {
    const u = url.trim();
    if (!u) return null;
    const det = detectLinkSource(u);
    if (!det) return null;
    if (det.id === 'gdrive' || det.id === 'cloud') {
      return {
        threads: 6,
        text: '雲端網盤容易對單檔過多連線觸發 403/429 限流（Google Drive 日下載約 10TB、單檔熱門上限），建議設為 4～8 線程。',
      };
    }
    if (det.id === 'openlist') {
      return {
        threads: 8,
        text: '偵測到 OpenList / Alist 站點：若後方掛載網盤建議控制在 4～8 線程；若為自架 NAS 可設 12～16 線程。',
      };
    }
    if (det.id === 'github' || det.id === 'huggingface') {
      return {
        threads: 16,
        text: '高速開源 CDN 支援高並發分段續傳，建議使用 16～32 線程。',
      };
    }
    return null;
  }, [url]);

  const duplicateTask = useMemo(() => {
    const activeUrl = (tab === 'media' ? mediaUrl : url).trim().replace(/\/+$/, '');
    if (!activeUrl || (!activeUrl.startsWith('http://') && !activeUrl.startsWith('https://'))) {
      return null;
    }
    return (
      tasks.find(
        (t) =>
          t.url.trim().replace(/\/+$/, '') === activeUrl ||
          t.finalUrl.trim().replace(/\/+$/, '') === activeUrl,
      ) ?? null
    );
  }, [tasks, tab, url, mediaUrl]);

  const detectedSource = useMemo(() => {
    const activeUrl = tab === 'media' ? mediaUrl : tab === 'direct' ? url : '';
    return detectLinkSource(activeUrl);
  }, [tab, url, mediaUrl]);

  useEffect(() => {
    if (!installingMediaTools) {
      setInstallProgress(null);
      return;
    }
    let alive = true;
    const poll = () => {
      void fluxClient
        .getMediaInstallProgress()
        .then((p) => {
          if (alive) setInstallProgress(p);
        })
        .catch(() => {});
    };
    poll();
    const timer = window.setInterval(poll, 250);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, [installingMediaTools]);

  if (!open) return null;

  const handlePickSaveDir = async () => {
    const chosen = await fluxClient.pickFolder(saveDir || settings?.defaultSaveDir);
    if (chosen) setSaveDir(chosen);
  };

  const handleInstallTools = async () => {
    setMediaInstallError(null);
    try {
      await installMediaTools();
    } catch (err) {
      setMediaInstallError(err instanceof Error ? err.message : String(err));
    }
  };

  const fillLabPreset = (
    preset: '128mb-turbo' | '256mb-extreme' | '48mb-antiban',
    threads: number,
  ) => {
    setTab('direct');
    setFilename('');
    setUrl(getLabStreamUrl(preset));
    setMaxConnections(threads);
    setForceMax(true);
    if (threads > 16) setShowAdvanced(true);
  };

  const selectedMediaOption: MediaFormatOption | undefined =
    mediaResult?.formats.find((f) => f.formatId === selectedFormatId) ??
    mediaResult?.formats[0];

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSubmitting(true);
    setSubmitError(null);

    try {
      const headers: Record<string, string> = {};
      if (cookie.trim()) headers['Cookie'] = cookie.trim();
      if (referer.trim()) headers['Referer'] = referer.trim();
      if (userAgent.trim()) headers['User-Agent'] = userAgent.trim();

      if (tab === 'direct') {
        if (!url.trim()) return;
        if (gdriveFolderResult) {
          const picked = gdriveFolderResult.files.filter((f) => gdriveSelectedIds.includes(f.id));
          if (picked.length === 0) {
            throw new Error('請至少勾選 1 個 Google Drive 資料夾內的檔案');
          }
          const baseDir = (saveDir.trim() || settings?.defaultSaveDir || '').replace(/[\\/]+$/, '');
          const folderNameSafe = gdriveFolderResult.folderName.replace(/[<>:"/\\|?*]+/g, '_').trim() || 'GoogleDrive';
          const folderRoot = baseDir ? `${baseDir}\\${folderNameSafe}` : folderNameSafe;
          await batchAddTasks(
            picked.map((f) => ({
              url: f.url,
              filename: f.name,
              saveDir: f.subpath
                ? `${folderRoot}\\${f.subpath.replace(/\//g, '\\')}`
                : folderRoot,
              maxConnections,
              forceMaxConnections: forceMax,
              speedLimitBps: Math.round(speedLimitMb * 1_048_576),
              headers,
              startImmediately,
              autoUpload: buildAutoUploadOverride(),
            })),
          );
          closeAddModal();
          return;
        }
        await addTask({
          url: url.trim(),
          filename: filename.trim() || undefined,
          saveDir: saveDir.trim() || undefined,
          category,
          maxConnections,
          forceMaxConnections: forceMax,
          speedLimitBps: Math.round(speedLimitMb * 1_048_576),
          headers,
          expectedSha256: expectedSha256.trim() || undefined,
          startImmediately,
          autoUpload: buildAutoUploadOverride(),
        });
        closeAddModal();
        return;
      }

      if (tab === 'media') {
        if (!mediaUrl.trim()) return;
        const opt = selectedMediaOption ?? {
          formatId: 'best-auto',
          label: '最佳可用畫質',
          ext: 'mp4',
          resolution: null,
          fps: null,
          filesizeApprox: null,
          vcodec: null,
          acodec: null,
          isAudioOnly: selectedFormatId === 'audio-mp3' || selectedFormatId === 'audio-m4a',
          selector:
            selectedFormatId === 'audio-mp3'
              ? 'bestaudio/best'
              : selectedFormatId === 'audio-m4a'
                ? 'bestaudio[ext=m4a]/bestaudio/best'
                : 'bestvideo+bestaudio/best',
        };
        const isAudio = opt.isAudioOnly;
        const playlistItems = mediaResult?.playlistItems ?? [];
        if (playlistItems.length > 1) {
          const picked = playlistItems.filter((item) =>
            selectedPlaylistUrls.includes(item.url),
          );
          if (picked.length === 0) {
            throw new Error('請至少勾選一部播放清單中的影片');
          }
          for (const ep of picked) {
            await addMediaTask({
              url: ep.url,
              title: `${String(ep.index).padStart(2, '0')}_${ep.title}`,
              saveDir: saveDir.trim() || undefined,
              formatSelector: opt.selector,
              audioOnly: isAudio,
              audioFormat: isAudio ? (opt.ext === 'm4a' ? 'm4a' : 'mp3') : undefined,
              mergeOutputFormat: isAudio ? undefined : 'mp4',
              embedSubtitles: !isAudio && embedSubtitles,
              headers,
              speedLimitBps: Math.round(speedLimitMb * 1_048_576),
              startImmediately,
              extractor: mediaResult?.extractor,
              thumbnail: mediaResult?.thumbnail ?? undefined,
              autoUpload: buildAutoUploadOverride(),
            });
          }
          closeAddModal();
          return;
        }
        await addMediaTask({
          url: mediaUrl.trim(),
          title: mediaTitle.trim() || mediaResult?.title || undefined,
          saveDir: saveDir.trim() || undefined,
          formatSelector: opt.selector,
          audioOnly: isAudio,
          audioFormat: isAudio ? (opt.ext === 'm4a' ? 'm4a' : 'mp3') : undefined,
          mergeOutputFormat: isAudio ? undefined : 'mp4',
          embedSubtitles: !isAudio && embedSubtitles,
          headers,
          speedLimitBps: Math.round(speedLimitMb * 1_048_576),
          startImmediately,
          extractor: mediaResult?.extractor,
          thumbnail: mediaResult?.thumbnail ?? undefined,
          autoUpload: buildAutoUploadOverride(),
        });
        closeAddModal();
        return;
      }

      if (tab === 'batch') {
        if (expandedBatchUrls.length === 0) {
          throw new Error('請至少輸入一筆有效的 http:// 或 https:// 網址');
        }
        await batchAddTasks(
          expandedBatchUrls.map((u) => ({
            url: u,
            saveDir: saveDir.trim() || undefined,
            maxConnections: batchThreads,
            forceMaxConnections: false,
            speedLimitBps: 0,
            headers,
            startImmediately: true,
          })),
        );
        closeAddModal();
        return;
      }

      if (tab === 'grabber') {
        if (grabSelectedUrls.length === 0) {
          throw new Error('請先掃描網頁並勾選至少一個要下載的檔案連結');
        }
        const byUrl = new Map((grabResult?.items ?? []).map((it) => [it.url, it]));
        await batchAddTasks(
          grabSelectedUrls.map((u) => {
            const meta = byUrl.get(u);
            return {
              url: u,
              filename: meta?.filename || undefined,
              saveDir: saveDir.trim() || undefined,
              maxConnections: batchThreads,
              forceMaxConnections: false,
              speedLimitBps: 0,
              headers,
              startImmediately: true,
              autoUpload: buildAutoUploadOverride(),
            };
          }),
        );
        closeAddModal();
      }
    } catch (err) {
      setSubmitError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const runGrabber = async () => {
    const trimmed = grabUrl.trim();
    if (!trimmed.startsWith('http://') && !trimmed.startsWith('https://')) {
      setGrabError('請輸入有效的 http:// 或 https:// 網頁網址');
      return;
    }
    setGrabLoading(true);
    setGrabError(null);
    setGrabResult(null);
    setGrabSelectedUrls([]);
    try {
      const headers: Record<string, string> = {};
      if (cookie.trim()) headers['Cookie'] = cookie.trim();
      if (referer.trim()) headers['Referer'] = referer.trim();
      if (userAgent.trim()) headers['User-Agent'] = userAgent.trim();
      const res = await fluxClient.grabSiteLinks(trimmed, headers, grabPassword.trim(), grabMaxDepth);
      setGrabResult(res);
      setGrabGroupFilter('all');
      setGrabSelectedExts([]);
      setGrabSearchText('');
      setGrabSelectedUrls(res.items.map((it) => it.url));
    } catch (e) {
      setGrabError(e instanceof Error ? e.message : String(e));
    } finally {
      setGrabLoading(false);
    }
  };

  const isDirectMediaHint = tab === 'direct' && isMediaPlatformUrl(url);

  const handleDirectUrlChange = (val: string) => {
    const parsedCurl = parseCurlCommand(val);
    if (parsedCurl) {
      setUrl(parsedCurl.url);
      if (parsedCurl.cookie) setCookie(parsedCurl.cookie);
      if (parsedCurl.referer) setReferer(parsedCurl.referer);
      if (parsedCurl.userAgent) setUserAgent(parsedCurl.userAgent);
      if (parsedCurl.cookie || parsedCurl.referer || parsedCurl.userAgent) {
        setShowAdvanced(true);
      }
      return;
    }
    setUrl(val);
  };

  return (
    <div className="modal-backdrop" onClick={closeAddModal}>
      <div className="modal-card" style={{ width: 'min(680px, 96vw)' }} onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: '12px', flexWrap: 'wrap' }}>
            <h2>新增下載任務</h2>
            <div className="segmented-switch" role="tablist">
              <button
                type="button"
                className={`segmented-btn ${tab === 'direct' ? 'active' : ''}`}
                onClick={() => setTab('direct')}
              >
                <Plus size={13} /> 一般檔案
              </button>
              <button
                type="button"
                className={`segmented-btn ${tab === 'media' ? 'active' : ''}`}
                onClick={() => setTab('media')}
              >
                <Video size={13} /> 影音平台 (YouTube / 串流)
              </button>
              <button
                type="button"
                className={`segmented-btn ${tab === 'batch' ? 'active' : ''}`}
                onClick={() => setTab('batch')}
              >
                <Layers size={13} /> 批次匯入
              </button>
              <button
                type="button"
                className={`segmented-btn ${tab === 'grabber' ? 'active' : ''}`}
                onClick={() => setTab('grabber')}
              >
                <Globe size={13} /> 網頁爬蟲
              </button>
            </div>
          </div>
          <button type="button" className="btn btn-icon btn-ghost" onClick={closeAddModal}>
            <X size={16} />
          </button>
        </div>

        <form onSubmit={(e) => void handleSubmit(e)}>
          <div className="modal-body">
            {detectedSource && (tab === 'direct' || tab === 'media') && (
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: '8px',
                  flexWrap: 'wrap',
                  padding: '8px 12px',
                  borderRadius: '9px',
                  background: detectedSource.bg,
                  border: `1px solid ${detectedSource.color}40`,
                  fontSize: '12px',
                }}
              >
                <div style={{ display: 'flex', alignItems: 'center', gap: '8px', minWidth: 0 }}>
                  <span
                    style={{
                      fontWeight: 700,
                      color: detectedSource.color,
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {detectedSource.icon} {detectedSource.label}
                  </span>
                  <span style={{ color: 'var(--text-secondary)', fontSize: '11.5px' }}>
                    {detectedSource.hint}
                  </span>
                </div>
                {detectedSource.route === 'bt' && (
                  <button
                    type="button"
                    className="btn btn-primary"
                    style={{ height: '26px', fontSize: '11.5px', flexShrink: 0 }}
                    onClick={() => {
                      const target = (tab === 'media' ? mediaUrl : url).trim();
                      closeAddModal();
                      openBtModal(target);
                    }}
                  >
                    🧲 改用 BT 引擎開啟
                  </button>
                )}
                {detectedSource.route === 'media' && tab === 'direct' && (
                  <button
                    type="button"
                    className="btn btn-primary"
                    style={{ height: '26px', fontSize: '11.5px', flexShrink: 0 }}
                    onClick={() => {
                      setMediaUrl(url.trim());
                      setTab('media');
                    }}
                  >
                    🎬 切換影音解析
                  </button>
                )}
              </div>
            )}

            {duplicateTask && (
              <div className="alert-banner warning" style={{ justifyContent: 'space-between', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
                <span>
                  偵測到重複下載：<strong>{duplicateTask.filename}</strong>（{statusLabel(duplicateTask.status)}）
                </span>
                <div style={{ display: 'flex', gap: '6px', flexShrink: 0 }}>
                  {duplicateTask.status === 'completed' && isTauriRuntime() && (
                    <>
                      <button
                        type="button"
                        className="btn btn-primary"
                        style={{ height: '26px', fontSize: '11.5px' }}
                        onClick={() => {
                          void fluxClient.openTaskFile(duplicateTask.id).catch(() => {});
                          closeAddModal();
                        }}
                      >
                        開啟檔案
                      </button>
                      <button
                        type="button"
                        className="btn"
                        style={{ height: '26px', fontSize: '11.5px' }}
                        onClick={() => {
                          void fluxClient.revealTaskInFolder(duplicateTask.id).catch(() => {});
                          closeAddModal();
                        }}
                      >
                        開啟資料夾
                      </button>
                    </>
                  )}
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '26px', fontSize: '11.5px' }}
                    onClick={() => {
                      void selectInspectedTask(duplicateTask.id, 'drawer');
                      closeAddModal();
                    }}
                  >
                    定位該任務
                  </button>
                </div>
              </div>
            )}

            {tab === 'direct' && (
              <>
                <div className="form-field">
                  <label>
                    <span>下載網址 (HTTP / HTTPS，或貼上瀏覽器 Copy as cURL 指令)</span>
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
                    placeholder="https://example.com/archive.zip 或貼上 curl '...' -H 'Cookie: ...'"
                    value={url}
                    onChange={(e) => handleDirectUrlChange(e.target.value)}
                    className="input-control mono"
                  />
                  {isDirectMediaHint && (
                    <div className="alert-banner info" style={{ justifyContent: 'space-between', alignItems: 'center' }}>
                      <span>偵測到 YouTube / 影音平台或串流網址，建議切換至「影音平台下載」以選擇 4K/1080p 或 MP3。</span>
                      <button
                        type="button"
                        className="btn btn-primary"
                        style={{ height: '26px', fontSize: '11.5px', flexShrink: 0 }}
                        onClick={() => {
                          setMediaUrl(url);
                          setTab('media');
                        }}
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
                      onClick={() => fillLabPreset('128mb-turbo', 16)}
                    >
                      <Zap size={12} /> 128MB 動態切分實測
                    </button>
                    <button
                      type="button"
                      className="btn"
                      style={{ height: '25px', fontSize: '11.5px', padding: '0 8px' }}
                      onClick={() => fillLabPreset('256mb-extreme', 32)}
                    >
                      <Sparkles size={12} /> 256MB 極速實測
                    </button>
                    <button
                      type="button"
                      className="btn"
                      style={{ height: '25px', fontSize: '11.5px', padding: '0 8px' }}
                      onClick={() => fillLabPreset('48mb-antiban', 24)}
                    >
                      <ShieldAlert size={12} /> 48MB 防封鎖 429 實測
                    </button>
                  </div>
                </div>

                {probeInfo && (
                  <div className="alert-banner info">
                    <CheckCircle2 size={15} style={{ flexShrink: 0, marginTop: '2px' }} />
                    <div style={{ display: 'flex', flexWrap: 'wrap', gap: '8px', alignItems: 'center' }}>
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
                    <label>儲存檔名 (自動過濾 Windows 非法字元)</label>
                    <input
                      type="text"
                      placeholder="留空將自動依伺服器標頭命名"
                      value={filename}
                      onChange={(e) => setFilename(e.target.value)}
                      className="input-control"
                    />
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
                      <button type="button" className="btn" onClick={() => void handlePickSaveDir()}>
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
                  <span>進階設定：1～64 多線程併發數、Cookie / Referer 認證標頭、SHA-256 校驗</span>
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
                              onClick={() => setCloudSafetyOpen(true)}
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
                        <label>預期 SHA-256 校驗碼 (選填)</label>
                        <input
                          type="text"
                          placeholder="64 位元十六進位雜湊值"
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
                {renderAutoUploadSelector()}
              </>
            )}

            {tab === 'media' && (
              <>
                <div className="panel-box" style={{ padding: '10px 12px' }}>
                  <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
                    <div style={{ fontSize: '12px' }}>
                      <strong>影音解析核心狀態：</strong>
                      <span className={`badge ${mediaTools?.ytDlpInstalled ? 'badge-success' : 'badge-warning'}`} style={{ marginLeft: '6px' }}>
                        yt-dlp {mediaTools?.ytDlpInstalled ? mediaTools.ytDlpVersion ?? '已安裝' : '未安裝'}
                      </span>
                      <span className={`badge ${mediaTools?.ffmpegInstalled ? 'badge-success' : 'badge-warning'}`} style={{ marginLeft: '6px' }}>
                        ffmpeg {mediaTools?.ffmpegInstalled ? '已就緒' : '未安裝 (合併4K需使用)'}
                      </span>
                    </div>
                    <button
                      type="button"
                      className="btn"
                      style={{ height: '27px', fontSize: '11.5px' }}
                      disabled={installingMediaTools}
                      onClick={() => void handleInstallTools()}
                    >
                      {installingMediaTools ? <Loader2 size={12} /> : <RefreshCw size={12} />}
                      {installingMediaTools
                        ? `安裝中 ${Math.round(installProgress?.percent ?? 0)}%...`
                        : mediaTools?.ytDlpInstalled && mediaTools?.ffmpegInstalled
                          ? '更新影音核心'
                          : '一鍵安裝影音核心'}
                    </button>
                  </div>
                  {installingMediaTools && (
                    <div style={{ marginTop: '10px', display: 'flex', flexDirection: 'column', gap: '5px' }}>
                      <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', fontSize: '11.5px', gap: '8px' }}>
                        <span style={{ color: 'var(--text-secondary)' }}>
                          {installProgress?.stage || '正在連線下載影音核心元件...'}
                        </span>
                        <span className="num-tabular" style={{ color: 'var(--accent-text)', fontWeight: 600, whiteSpace: 'nowrap' }}>
                          {installProgress && installProgress.totalBytes > 0
                            ? `${formatBytes(installProgress.downloadedBytes)} / ${formatBytes(installProgress.totalBytes)} (${Math.round(installProgress.percent)}%)`
                            : `${Math.round(installProgress?.percent ?? 0)}%`}
                        </span>
                      </div>
                      <div className="progress-track" style={{ height: '6px' }}>
                        <div
                          className="progress-fill"
                          style={{
                            width: `${Math.max(3, Math.min(100, Math.round(installProgress?.percent ?? 5)))}%`,
                            transition: 'width 200ms ease',
                          }}
                        />
                      </div>
                    </div>
                  )}
                  {mediaInstallError && (
                    <div style={{ fontSize: '11.5px', color: 'var(--status-danger)', marginTop: '6px' }}>{mediaInstallError}</div>
                  )}
                </div>

                <div className="form-field">
                  <label>YouTube / B站 / TikTok / X / IG / HLS(.m3u8) 網址</label>
                  <div style={{ display: 'flex', gap: '8px' }}>
                    <input
                      type="url"
                      required
                      autoFocus
                      placeholder="https://www.youtube.com/watch?v=..."
                      value={mediaUrl}
                      onChange={(e) => setMediaUrl(e.target.value)}
                      className="input-control mono"
                    />
                    <button
                      type="button"
                      className="btn btn-primary"
                      disabled={mediaProbing || !mediaUrl.trim()}
                      onClick={() => void handleProbeMedia()}
                    >
                      {mediaProbing ? <Loader2 size={14} /> : <Search size={14} />}
                      {mediaProbing ? '解析中...' : '解析畫質'}
                    </button>
                  </div>
                </div>

                {mediaError && <div className="alert-banner danger">{mediaError}</div>}

                {mediaResult && (
                  <div className="media-preview-card">
                    {mediaResult.thumbnail && (
                      <img src={mediaResult.thumbnail} alt="" referrerPolicy="no-referrer" className="media-thumb" />
                    )}
                    <div className="media-preview-meta">
                      <div className="media-preview-title">{mediaResult.title}</div>
                      <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap', fontSize: '11.5px', color: 'var(--text-secondary)' }}>
                        <span className="badge badge-accent">{mediaResult.extractor}</span>
                        {mediaResult.uploader && <span>{mediaResult.uploader}</span>}
                        <span>· {formatDuration(mediaResult.durationSecs)}</span>
                        {mediaResult.isPlaylist && (
                          <span className="badge badge-warning">
                            播放清單 ({mediaResult.playlistCount ?? '?'} 部)
                          </span>
                        )}
                      </div>
                    </div>
                  </div>
                )}

                {mediaResult?.playlistItems && mediaResult.playlistItems.length > 1 && (
                  <div className="panel-box" style={{ display: 'grid', gap: '8px', fontSize: '12px' }}>
                    <div className="panel-box-header">
                      <span>
                        播放清單選集（已選 {selectedPlaylistUrls.length} / {mediaResult.playlistItems.length} 部）
                      </span>
                      <div style={{ display: 'flex', gap: '6px' }}>
                        <button
                          type="button"
                          className="btn"
                          style={{ height: '24px', padding: '0 8px', fontSize: '11px' }}
                          onClick={() =>
                            setSelectedPlaylistUrls(mediaResult.playlistItems!.map((i) => i.url))
                          }
                        >
                          全選
                        </button>
                        <button
                          type="button"
                          className="btn"
                          style={{ height: '24px', padding: '0 8px', fontSize: '11px' }}
                          onClick={() => setSelectedPlaylistUrls([])}
                        >
                          全不選
                        </button>
                      </div>
                    </div>
                    <div
                      style={{
                        maxHeight: '165px',
                        overflowY: 'auto',
                        display: 'grid',
                        gap: '4px',
                        paddingRight: '4px',
                      }}
                    >
                      {mediaResult.playlistItems.map((ep) => {
                        const checked = selectedPlaylistUrls.includes(ep.url);
                        return (
                          <label
                            key={`${ep.index}-${ep.url}`}
                            style={{
                              display: 'flex',
                              alignItems: 'center',
                              justifyContent: 'space-between',
                              gap: '8px',
                              padding: '4px 6px',
                              borderRadius: '6px',
                              background: checked ? 'var(--accent-soft)' : 'transparent',
                              cursor: 'pointer',
                            }}
                          >
                            <span style={{ display: 'flex', alignItems: 'center', gap: '6px', minWidth: 0 }}>
                              <input
                                type="checkbox"
                                className="task-checkbox"
                                checked={checked}
                                onChange={() =>
                                  setSelectedPlaylistUrls((prev) =>
                                    prev.includes(ep.url)
                                      ? prev.filter((u) => u !== ep.url)
                                      : [...prev, ep.url],
                                  )
                                }
                              />
                              <span className="num-tabular" style={{ color: 'var(--text-muted)' }}>
                                #{ep.index}
                              </span>
                              <span
                                style={{
                                  overflow: 'hidden',
                                  textOverflow: 'ellipsis',
                                  whiteSpace: 'nowrap',
                                }}
                                title={ep.title}
                              >
                                {ep.title}
                              </span>
                            </span>
                            {ep.durationSecs !== null && (
                              <span className="num-tabular" style={{ color: 'var(--text-muted)', flexShrink: 0 }}>
                                {formatDuration(ep.durationSecs)}
                              </span>
                            )}
                          </label>
                        );
                      })}
                    </div>
                  </div>
                )}

                <div className="form-field">
                  <label>選擇畫質 / 純音訊格式</label>
                  <div className="format-grid">
                    {(mediaResult?.formats ?? [
                      {
                        formatId: 'best-auto',
                        label: '最佳可用畫質 (自動合併音畫) · MP4',
                        ext: 'mp4',
                        resolution: 'Auto',
                        fps: null,
                        filesizeApprox: null,
                        vcodec: null,
                        acodec: null,
                        isAudioOnly: false,
                        selector: 'bestvideo+bestaudio/best',
                      },
                      {
                        formatId: 'audio-mp3',
                        label: '純音訊萃取 (最高音質) · MP3',
                        ext: 'mp3',
                        resolution: null,
                        fps: null,
                        filesizeApprox: null,
                        vcodec: null,
                        acodec: null,
                        isAudioOnly: true,
                        selector: 'bestaudio/best',
                      },
                      {
                        formatId: 'audio-m4a',
                        label: '純音訊原音封裝 · M4A',
                        ext: 'm4a',
                        resolution: null,
                        fps: null,
                        filesizeApprox: null,
                        vcodec: null,
                        acodec: null,
                        isAudioOnly: true,
                        selector: 'bestaudio[ext=m4a]/bestaudio/best',
                      },
                    ]).map((fmt) => (
                      <button
                        key={fmt.formatId}
                        type="button"
                        className={`format-card ${selectedFormatId === fmt.formatId ? 'active' : ''}`}
                        onClick={() => setSelectedFormatId(fmt.formatId)}
                      >
                        <div style={{ display: 'flex', alignItems: 'center', gap: '6px', fontWeight: 600, fontSize: '12px' }}>
                          {fmt.isAudioOnly ? <Music size={13} /> : <Video size={13} />}
                          <span>{fmt.label}</span>
                        </div>
                        <div style={{ fontSize: '11px', color: 'var(--text-muted)' }}>
                          {fmt.filesizeApprox ? `約 ${formatBytes(fmt.filesizeApprox)}` : `格式 .${fmt.ext}`}
                        </div>
                      </button>
                    ))}
                  </div>
                </div>

                <div className="form-row-2">
                  <div className="form-field">
                    <label>儲存檔名 (選填，自動套用影片標題)</label>
                    <input
                      type="text"
                      placeholder="留空依影片標題命名"
                      value={mediaTitle}
                      onChange={(e) => setMediaTitle(e.target.value)}
                      className="input-control"
                    />
                  </div>
                  <div className="form-field">
                    <label>儲存目錄</label>
                    <div style={{ display: 'flex', gap: '6px' }}>
                      <input
                        type="text"
                        value={saveDir}
                        onChange={(e) => setSaveDir(e.target.value)}
                        className="input-control mono"
                      />
                      {inTauri && (
                        <button type="button" className="btn" onClick={() => void handlePickSaveDir()}>
                          <FolderOpen size={14} />
                        </button>
                      )}
                    </div>
                  </div>
                </div>

                <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer', fontSize: '12px' }}>
                  <input
                    type="checkbox"
                    checked={embedSubtitles}
                    onChange={(e) => setEmbedSubtitles(e.target.checked)}
                  />
                  下載並內嵌多語系字幕 (繁中 / 簡中 / 英文，需已安裝 ffmpeg)
                </label>
                {renderAutoUploadSelector()}
              </>
            )}

            {tab === 'batch' && (
              <>
                <div className="alert-banner info">
                  <span>
                    每行貼上一個下載網址，或使用數字通配符例如{' '}
                    <span className="mono">https://cdn.example.com/data_[01-12].zip</span>{' '}
                    自動展開成連續任務。
                  </span>
                </div>

                <div className="form-field">
                  <label>
                    <span>批次下載網址清單</span>
                    <span className="badge badge-accent num-tabular">
                      共辨識 {expandedBatchUrls.length} 個有效連結
                    </span>
                  </label>
                  <textarea
                    rows={7}
                    autoFocus
                    placeholder={'https://example.com/part_01.zip\nhttps://example.com/part_[02-05].zip'}
                    value={batchText}
                    onChange={(e) => setBatchText(e.target.value)}
                    className="textarea-control mono"
                  />
                </div>

                <div className="form-row-2">
                  <div className="form-field">
                    <label>儲存目錄</label>
                    <div style={{ display: 'flex', gap: '6px' }}>
                      <input
                        type="text"
                        value={saveDir}
                        onChange={(e) => setSaveDir(e.target.value)}
                        className="input-control mono"
                      />
                      {inTauri && (
                        <button type="button" className="btn" onClick={() => void handlePickSaveDir()}>
                          <FolderOpen size={14} />
                        </button>
                      )}
                    </div>
                  </div>
                  <div className="form-field">
                    <label>單任務最大線程數 ({batchThreads})</label>
                    <input
                      type="range"
                      min={1}
                      max={64}
                      value={batchThreads}
                      onChange={(e) => setBatchThreads(Number(e.target.value))}
                      className="range-slider"
                    />
                  </div>
                </div>
              </>
            )}

            {tab === 'grabber' && (
              <>
                <div className="form-field">
                  <label style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px' }}>
                    <span>輸入要掃描的網頁 / OpenList / Alist 網址 (自動擷取檔案、影音、壓縮檔與子目錄)</span>
                    <button
                      type="button"
                      className="btn"
                      style={{ height: '24px', fontSize: '11px', padding: '0 8px' }}
                      onClick={() => setCloudSafetyOpen(true)}
                    >
                      <ShieldCheck size={12} /> 爬蟲與線程規則
                    </button>
                  </label>
                  <div style={{ display: 'flex', gap: '8px' }}>
                    <input
                      type="text"
                      autoFocus
                      placeholder="https://openlist.chenqunxue.com/ 或 https://example.com/downloads/"
                      value={grabUrl}
                      onChange={(e) => setGrabUrl(e.target.value)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter') {
                          e.preventDefault();
                          void runGrabber();
                        }
                      }}
                      className="input-control mono"
                    />
                    <button
                      type="button"
                      className="btn btn-primary"
                      disabled={grabLoading || !grabUrl.trim()}
                      onClick={() => void runGrabber()}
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
                    <div
                      className="panel-box"
                      style={{ padding: '8px 10px', display: 'grid', gap: '8px' }}
                    >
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
                        <div style={{ display: 'flex', alignItems: 'center', gap: '5px', flexWrap: 'wrap', paddingTop: '2px', borderTop: '1px solid var(--border-subtle)' }}>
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
            )}

            {submitError && <div className="alert-banner danger">{submitError}</div>}
          </div>

          <div className="modal-footer">
            <button type="button" className="btn" onClick={closeAddModal}>
              取消
            </button>
            <button
              id="submit-add-task-btn"
              type="submit"
              disabled={
                submitting ||
                (tab === 'direct' && !url.trim()) ||
                (tab === 'media' && !mediaUrl.trim()) ||
                (tab === 'batch' && expandedBatchUrls.length === 0) ||
                (tab === 'grabber' && grabSelectedUrls.length === 0)
              }
              className="btn btn-primary"
            >
              <Download size={15} />{' '}
              {submitting
                ? '正在建立任務...'
                : tab === 'batch'
                  ? `加入 ${expandedBatchUrls.length} 個批次任務`
                  : tab === 'grabber'
                    ? `加入 ${grabSelectedUrls.length} 個爬蟲連結`
                    : tab === 'media'
                      ? '加入影音下載佇列'
                      : '立即加入下載佇列'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};
