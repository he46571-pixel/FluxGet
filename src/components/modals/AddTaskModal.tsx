import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Download, Globe, Layers, Plus, Video, X } from 'lucide-react';
import { fluxClient, getLabStreamUrl, isMediaPlatformUrl, isTauriRuntime } from '../../ipc/client';
import type {
  Category,
  GdriveFolderExpandResult,
  MediaFormatOption,
  MediaInstallProgress,
  MediaProbeResult,
  ProbeResult,
  SiteGrabResult,
  WebDavProfile,
} from '../../ipc/types';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { statusLabel } from '../../utils/format';
import { detectLinkSource } from '../../utils/linkDetector';
import { BatchImportTab } from './add-task/BatchImportTab';
import { DirectDownloadTab } from './add-task/DirectDownloadTab';
import { MediaParseTab } from './add-task/MediaParseTab';
import { SiteGrabberTab } from './add-task/SiteGrabberTab';
import {
  buildAutoUploadOverride,
  buildRequestHeaders,
  expandBatchLines,
  isGdriveFolderUrl,
  type AddModalTab,
  type AutoUploadFormState,
  type AutoUploadKind,
} from './add-task/types';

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

  const [tab, setTab] = useState<AddModalTab>('direct');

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
  const [extraHeaders, setExtraHeaders] = useState<Record<string, string>>({});
  const [expectedSha256, setExpectedSha256] = useState('');
  const [proxyOverride, setProxyOverride] = useState('');
  const [mirrorUrlsText, setMirrorUrlsText] = useState('');
  const [startImmediately, setStartImmediately] = useState(true);
  const [showAdvanced, setShowAdvanced] = useState(false);

  // Auto-upload override state
  const [autoUploadKind, setAutoUploadKind] = useState<AutoUploadKind>('inherit');
  const [autoUploadProfileId, setAutoUploadProfileId] = useState('');
  const [autoUploadRemoteDir, setAutoUploadRemoteDir] = useState('');
  const [autoUploadSmbPath, setAutoUploadSmbPath] = useState('');
  const [autoUploadSmbProfileId, setAutoUploadSmbProfileId] = useState('');
  const [webdavProfiles, setWebdavProfiles] = useState<WebDavProfile[]>([]);
  const smbProfiles = settings?.smbProfiles ?? [];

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

  const autoUploadState: AutoUploadFormState = {
    kind: autoUploadKind,
    profileId: autoUploadProfileId,
    remoteDir: autoUploadRemoteDir,
    smbPath: autoUploadSmbPath,
    smbProfileId: autoUploadSmbProfileId,
    webdavProfiles,
    smbProfiles,
  };

  const handleAutoUploadChange = (patch: Partial<AutoUploadFormState>) => {
    if (patch.kind !== undefined) setAutoUploadKind(patch.kind);
    if (patch.profileId !== undefined) setAutoUploadProfileId(patch.profileId);
    if (patch.remoteDir !== undefined) setAutoUploadRemoteDir(patch.remoteDir);
    if (patch.smbPath !== undefined) setAutoUploadSmbPath(patch.smbPath);
    if (patch.smbProfileId !== undefined) setAutoUploadSmbProfileId(patch.smbProfileId);
  };

  useEffect(() => {
    if (open && inTauri) {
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
  }, [open, inTauri, autoUploadProfileId]);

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

    let initCookie = '';
    let initReferer = '';
    let initUa = '';
    const initExtra: Record<string, string> = {};
    for (const [k, v] of Object.entries(presetHeaders ?? {})) {
      const kl = k.toLowerCase();
      if (kl === 'cookie') initCookie = v;
      else if (kl === 'referer') initReferer = v;
      else if (kl === 'user-agent') initUa = v;
      else initExtra[k] = v;
    }
    setCookie(initCookie);
    setReferer(initReferer);
    setUserAgent(initUa);
    setExtraHeaders(initExtra);

    setExpectedSha256('');
    setProxyOverride('');
    setMirrorUrlsText('');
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
        const headers = buildRequestHeaders({ cookie, referer, userAgent, extraHeaders });
        const res = await fluxClient.probeUrl({
          url: trimmed,
          headers,
          proxyOverride: proxyOverride.trim() || undefined,
        });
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
  }, [url, cookie, referer, userAgent, extraHeaders, proxyOverride, open, tab]);

  const handleProbeMedia = async (targetUrl?: string) => {
    const u = (targetUrl ?? mediaUrl).trim();
    if (!u.startsWith('http://') && !u.startsWith('https://')) return;
    setMediaProbing(true);
    setMediaError(null);
    setMediaResult(null);
    try {
      const headers = buildRequestHeaders({ cookie, referer, userAgent, extraHeaders });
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
      const headers = buildRequestHeaders({ cookie, referer, userAgent, extraHeaders });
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

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSubmitting(true);
    setSubmitError(null);

    try {
      const headers = buildRequestHeaders({ cookie, referer, userAgent, extraHeaders });
      const autoUpload = buildAutoUploadOverride(autoUploadState);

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
              autoUpload,
            })),
          );
          closeAddModal();
          return;
        }
        const trimmedHash = expectedSha256.trim();
        const mirrorUrls = mirrorUrlsText
          .split(/\r?\n/)
          .map((s) => s.trim())
          .filter((s) => s.startsWith('http://') || s.startsWith('https://'));

        await addTask({
          url: url.trim(),
          filename: filename.trim() || undefined,
          saveDir: saveDir.trim() || undefined,
          category,
          maxConnections,
          forceMaxConnections: forceMax,
          speedLimitBps: Math.round(speedLimitMb * 1_048_576),
          headers,
          expectedSha256:
            trimmedHash && /^[0-9a-fA-F]{64}$/.test(trimmedHash) ? trimmedHash : undefined,
          expectedHash: trimmedHash || undefined,
          proxyOverride: proxyOverride.trim() || undefined,
          mirrorUrls: mirrorUrls.length > 0 ? mirrorUrls : undefined,
          startImmediately,
          autoUpload,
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
              autoUpload,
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
          autoUpload,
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
              autoUpload,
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

  return (
    <div className="modal-backdrop" onClick={closeAddModal}>
      <div className="modal-card" style={{ width: 'min(680px, 96vw)' }} onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <div className="modal-title-group">
            <div className="modal-title-icon">
              <Download size={18} />
            </div>
            <div>
              <h2>新增下載任務</h2>
              <div className="modal-subtitle">智能自動解析協議、伺服器支援度與多線程分段</div>
            </div>
          </div>
          <button type="button" className="btn btn-icon btn-ghost" onClick={closeAddModal}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-tabs-bar">
          <div className="segmented-switch" role="tablist">
            <button
              type="button"
              className={`segmented-btn ${tab === 'direct' ? 'active' : ''}`}
              onClick={() => setTab('direct')}
            >
              <Plus size={13} /> 一般直連
            </button>
            <button
              type="button"
              className={`segmented-btn ${tab === 'media' ? 'active' : ''}`}
              onClick={() => setTab('media')}
            >
              <Video size={13} /> 影音串流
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
              <Globe size={13} /> 全站嗅探
            </button>
          </div>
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
                  <span style={{ fontWeight: 700, color: detectedSource.color, whiteSpace: 'nowrap' }}>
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
                {tab === 'direct' &&
                  /(^https?:\/\/)?(huggingface\.co\/|github\.com\/[^/]+\/[^/]+\/releases)/i.test(
                    url.trim(),
                  ) && (
                    <button
                      type="button"
                      className="btn btn-primary"
                      style={{ height: '26px', fontSize: '11.5px', flexShrink: 0 }}
                      onClick={() => {
                        const target = url.trim();
                        const st = useDownloadStore.getState();
                        st.closeAddModal();
                        st.openModelHub(target);
                      }}
                    >
                      🤖 Model Hub 權重檢視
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
                  {duplicateTask.status === 'completed' && inTauri && (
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
              <DirectDownloadTab
                url={url}
                setUrl={setUrl}
                filename={filename}
                setFilename={setFilename}
                saveDir={saveDir}
                setSaveDir={setSaveDir}
                category={category}
                setCategory={setCategory}
                maxConnections={maxConnections}
                setMaxConnections={setMaxConnections}
                forceMax={forceMax}
                setForceMax={setForceMax}
                speedLimitMb={speedLimitMb}
                setSpeedLimitMb={setSpeedLimitMb}
                cookie={cookie}
                setCookie={setCookie}
                referer={referer}
                setReferer={setReferer}
                userAgent={userAgent}
                setUserAgent={setUserAgent}
                extraHeaders={extraHeaders}
                setExtraHeaders={setExtraHeaders}
                expectedSha256={expectedSha256}
                setExpectedSha256={setExpectedSha256}
                proxyOverride={proxyOverride}
                setProxyOverride={setProxyOverride}
                mirrorUrlsText={mirrorUrlsText}
                setMirrorUrlsText={setMirrorUrlsText}
                startImmediately={startImmediately}
                setStartImmediately={setStartImmediately}
                showAdvanced={showAdvanced}
                setShowAdvanced={setShowAdvanced}
                probing={probing}
                probeInfo={probeInfo}
                probeError={probeError}
                gdriveFolderLoading={gdriveFolderLoading}
                gdriveFolderResult={gdriveFolderResult}
                gdriveFolderError={gdriveFolderError}
                gdriveSelectedIds={gdriveSelectedIds}
                setGdriveSelectedIds={setGdriveSelectedIds}
                directSafetyAdvice={directSafetyAdvice}
                autoUploadState={autoUploadState}
                onAutoUploadChange={handleAutoUploadChange}
                onPickSaveDir={handlePickSaveDir}
                onFillLabPreset={fillLabPreset}
                onSwitchToMedia={(u) => {
                  setMediaUrl(u);
                  setTab('media');
                }}
                onOpenCloudSafety={() => setCloudSafetyOpen(true)}
              />
            )}

            {tab === 'media' && (
              <MediaParseTab
                mediaUrl={mediaUrl}
                setMediaUrl={setMediaUrl}
                mediaTitle={mediaTitle}
                setMediaTitle={setMediaTitle}
                saveDir={saveDir}
                setSaveDir={setSaveDir}
                mediaTools={mediaTools}
                installingMediaTools={installingMediaTools}
                installProgress={installProgress}
                mediaInstallError={mediaInstallError}
                mediaProbing={mediaProbing}
                mediaResult={mediaResult}
                mediaError={mediaError}
                selectedFormatId={selectedFormatId}
                setSelectedFormatId={setSelectedFormatId}
                selectedPlaylistUrls={selectedPlaylistUrls}
                setSelectedPlaylistUrls={setSelectedPlaylistUrls}
                embedSubtitles={embedSubtitles}
                setEmbedSubtitles={setEmbedSubtitles}
                autoUploadState={autoUploadState}
                onAutoUploadChange={handleAutoUploadChange}
                onInstallTools={handleInstallTools}
                onProbeMedia={handleProbeMedia}
                onPickSaveDir={handlePickSaveDir}
              />
            )}

            {tab === 'batch' && (
              <BatchImportTab
                batchText={batchText}
                setBatchText={setBatchText}
                expandedBatchUrls={expandedBatchUrls}
                saveDir={saveDir}
                setSaveDir={setSaveDir}
                batchThreads={batchThreads}
                setBatchThreads={setBatchThreads}
                onPickSaveDir={handlePickSaveDir}
              />
            )}

            {tab === 'grabber' && (
              <SiteGrabberTab
                grabUrl={grabUrl}
                setGrabUrl={setGrabUrl}
                grabPassword={grabPassword}
                setGrabPassword={setGrabPassword}
                grabMaxDepth={grabMaxDepth}
                setGrabMaxDepth={setGrabMaxDepth}
                grabLoading={grabLoading}
                grabResult={grabResult}
                grabError={grabError}
                grabGroupFilter={grabGroupFilter}
                setGrabGroupFilter={setGrabGroupFilter}
                grabSelectedExts={grabSelectedExts}
                setGrabSelectedExts={setGrabSelectedExts}
                grabSearchText={grabSearchText}
                setGrabSearchText={setGrabSearchText}
                grabSelectedUrls={grabSelectedUrls}
                setGrabSelectedUrls={setGrabSelectedUrls}
                grabExtCounts={grabExtCounts}
                filteredGrabItems={filteredGrabItems}
                onRunGrabber={runGrabber}
                onOpenCloudSafety={() => setCloudSafetyOpen(true)}
              />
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
