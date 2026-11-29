import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  ArrowDown,
  ArrowUp,
  CheckSquare,
  ChevronDown,
  ChevronRight,
  FolderOpen,
  Magnet,
  Pause,
  Play,
  Plus,
  RefreshCw,
  Search,
  Settings,
  Trash2,
  Upload,
  X,
} from 'lucide-react';
import { fluxClient } from '../../ipc/client';
import type { BtSettings, TorrentProbeResult, TorrentTaskSnapshot } from '../../ipc/types';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { formatBytes, formatEta, formatSpeed } from '../../utils/format';
import { detectLinkSource } from '../../utils/linkDetector';

interface BtManagerModalProps {
  open: boolean;
  presetSource?: string;
  presetTorrentFile?: { filename: string; base64: string } | null;
  onClose: () => void;
}

type BtTab = 'tasks' | 'add' | 'settings';

export const BtManagerModal: React.FC<BtManagerModalProps> = ({
  open,
  presetSource = '',
  presetTorrentFile = null,
  onClose,
}) => {
  const showToast = useDownloadStore((s) => s.showToast);
  const engineSettings = useDownloadStore((s) => s.settings);

  const [tab, setTab] = useState<BtTab>(presetSource || presetTorrentFile ? 'add' : 'tasks');
  const [torrents, setTorrents] = useState<TorrentTaskSnapshot[]>([]);
  const [expandedId, setExpandedId] = useState<number | null>(null);
  const [deleteFilesFlag, setDeleteFilesFlag] = useState(false);

  // Add tab state
  const [source, setSource] = useState(presetSource);
  const [torrentBase64, setTorrentBase64] = useState<string | null>(
    presetTorrentFile?.base64 ?? null,
  );
  const [pickedFileName, setPickedFileName] = useState(presetTorrentFile?.filename ?? '');
  const [saveDir, setSaveDir] = useState('');
  const [seedRatioLimit, setSeedRatioLimit] = useState<number>(0);
  const [probing, setProbing] = useState(false);
  const [adding, setAdding] = useState(false);
  const [probeResult, setProbeResult] = useState<TorrentProbeResult | null>(null);
  const [selectedFiles, setSelectedFiles] = useState<Set<number>>(new Set());
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  // Settings tab state
  const [btSettings, setBtSettings] = useState<BtSettings>({
    uploadLimitBps: 0,
    downloadLimitBps: 0,
    seedRatioLimit: 0,
    usePublicTrackers: true,
    autoCreateSubfolder: true,
    customTrackers: [],
  });
  const [customTrackersText, setCustomTrackersText] = useState('');
  const [savingSettings, setSavingSettings] = useState(false);
  const [torrentAssociated, setTorrentAssociated] = useState(false);
  const [associatingTorrent, setAssociatingTorrent] = useState(false);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (!open) return;
    if (presetTorrentFile) {
      setPickedFileName(presetTorrentFile.filename);
      setTorrentBase64(presetTorrentFile.base64);
      setSource('');
      setProbeResult(null);
      setErrorMsg(null);
      setTab('add');
      setProbing(true);
      void fluxClient
        .btProbe('', presetTorrentFile.base64)
        .then((res) => {
          setProbeResult(res);
          setSelectedFiles(new Set(res.files.map((f) => f.id)));
        })
        .catch((e) => setErrorMsg(String(e)))
        .finally(() => setProbing(false));
    } else if (presetSource) {
      setSource(presetSource);
      setTab('add');
    }
    setSaveDir((prev) => prev || engineSettings?.defaultSaveDir || '');
    void fluxClient
      .btGetSettings()
      .then((s) => {
        setBtSettings({ autoCreateSubfolder: true, ...s });
        setCustomTrackersText((s.customTrackers || []).join('\n'));
        setSeedRatioLimit(s.seedRatioLimit);
      })
      .catch(() => {});
    void fluxClient
      .checkTorrentAssociation()
      .then(setTorrentAssociated)
      .catch(() => {});
  }, [open, presetSource, presetTorrentFile, engineSettings?.defaultSaveDir]);

  // Poll live BT stats every 1s while modal is open
  useEffect(() => {
    if (!open) return;
    let alive = true;
    const refresh = () => {
      void fluxClient
        .btList()
        .then((list) => {
          if (alive) setTorrents(list);
        })
        .catch(() => {});
    };
    refresh();
    const timer = window.setInterval(refresh, 1000);
    return () => {
      alive = false;
      window.clearInterval(timer);
    };
  }, [open]);

  const selectedBytes = useMemo(() => {
    if (!probeResult) return 0;
    return probeResult.files
      .filter((f) => selectedFiles.has(f.id))
      .reduce((acc, f) => acc + f.length, 0);
  }, [probeResult, selectedFiles]);

  const btDetected = useMemo(() => detectLinkSource(source), [source]);

  const { totalDownBps, totalUpBps } = useMemo(() => {
    let d = 0;
    let u = 0;
    for (const t of torrents) {
      d += t.downloadSpeedBps;
      u += t.uploadSpeedBps;
    }
    return { totalDownBps: d, totalUpBps: u };
  }, [torrents]);

  if (!open) return null;

  const handleFilePick = (file: File) => {
    setPickedFileName(file.name);
    setSource('');
    setProbeResult(null);
    setErrorMsg(null);
    const reader = new FileReader();
    reader.onload = () => {
      const result = typeof reader.result === 'string' ? reader.result : '';
      setTorrentBase64(result);
    };
    reader.readAsDataURL(file);
  };

  const handleProbe = async () => {
    setErrorMsg(null);
    setProbing(true);
    try {
      const res = await fluxClient.btProbe(source.trim(), torrentBase64);
      setProbeResult(res);
      setSelectedFiles(new Set(res.files.map((f) => f.id)));
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setProbing(false);
    }
  };

  const handleAddTorrent = async () => {
    setErrorMsg(null);
    if (!source.trim() && !torrentBase64) {
      setErrorMsg('請先貼上 magnet: 磁力連結或選擇 .torrent 種子檔');
      return;
    }
    if (probeResult && selectedFiles.size === 0) {
      setErrorMsg('請至少勾選 1 個要下載的檔案');
      return;
    }
    setAdding(true);
    try {
      const onlyFiles =
        probeResult && selectedFiles.size < probeResult.files.length
          ? Array.from(selectedFiles).sort((a, b) => a - b)
          : null;

      await fluxClient.btAdd({
        source: source.trim(),
        torrentBase64,
        saveDir: saveDir.trim() || null,
        onlyFiles,
        startImmediately: true,
        seedRatioLimit,
      });
      setSource('');
      setTorrentBase64(null);
      setPickedFileName('');
      setProbeResult(null);
      setTab('tasks');
      showToast('已加入 BT／磁力下載佇列', 'success');
      const list = await fluxClient.btList();
      setTorrents(list);
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setAdding(false);
    }
  };

  const handlePickFolder = async () => {
    const chosen = await fluxClient.pickFolder(saveDir || undefined);
    if (chosen) setSaveDir(chosen);
  };

  const handleSaveSettings = async () => {
    setSavingSettings(true);
    try {
      const parsedTrackers = customTrackersText
        .split(/\r?\n/)
        .map((s) => s.trim())
        .filter((s) => s.length > 0);
      const saved = await fluxClient.btUpdateSettings({
        ...btSettings,
        customTrackers: parsedTrackers,
      });
      setBtSettings(saved);
      setCustomTrackersText((saved.customTrackers || []).join('\n'));
      setSeedRatioLimit(saved.seedRatioLimit);
      showToast('已套用 BT 引擎限速、做種與 Tracker 設定', 'success');
    } catch (e) {
      showToast(`儲存失敗：${String(e)}`, 'error');
    } finally {
      setSavingSettings(false);
    }
  };

  const toggleLiveFile = async (t: TorrentTaskSnapshot, fileId: number) => {
    const next = new Set(t.files.filter((f) => f.included).map((f) => f.id));
    if (next.has(fileId)) {
      if (next.size <= 1) {
        showToast('至少需保留 1 個檔案', 'info');
        return;
      }
      next.delete(fileId);
    } else {
      next.add(fileId);
    }
    try {
      await fluxClient.btUpdateFiles(t.id, Array.from(next));
      showToast('已更新挑檔下載清單', 'success');
    } catch (e) {
      showToast(`更新失敗：${String(e)}`, 'error');
    }
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: '780px', maxWidth: '94vw', maxHeight: '86vh' }}
        onClick={(e) => e.stopPropagation()}
        onDragOver={(e) => e.preventDefault()}
        onDrop={(e) => {
          e.preventDefault();
          const f = e.dataTransfer.files?.[0];
          if (f && f.name.toLowerCase().endsWith('.torrent')) {
            handleFilePick(f);
            setTab('add');
          }
        }}
      >
        <div className="modal-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: '10px' }}>
            <Magnet size={18} style={{ color: '#bf5af2' }} />
            <h2 style={{ margin: 0, fontSize: '15.5px' }}>BT 種子 / 磁力連結引擎</h2>
            <div className="segmented-control" style={{ marginLeft: '6px' }}>
              <button
                type="button"
                className={tab === 'tasks' ? 'active' : ''}
                onClick={() => setTab('tasks')}
              >
                BT 任務 ({torrents.length})
              </button>
              <button
                type="button"
                className={tab === 'add' ? 'active' : ''}
                onClick={() => setTab('add')}
              >
                <Plus size={12} /> 新增種子 / 磁力
              </button>
              <button
                type="button"
                className={tab === 'settings' ? 'active' : ''}
                onClick={() => setTab('settings')}
              >
                <Settings size={12} /> 限速與做種
              </button>
            </div>
          </div>
          <button type="button" className="btn btn-icon btn-ghost" onClick={onClose}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body" style={{ display: 'flex', flexDirection: 'column', gap: '12px' }}>
          {tab === 'add' && (
            <>
              <div className="form-field">
                <label className="form-label">磁力連結（magnet:?xt=... / 40 碼 Hash）或 .torrent 網址</label>
                <div style={{ display: 'flex', gap: '8px' }}>
                  <input
                    type="text"
                    className="input-control mono"
                    placeholder="magnet:?xt=urn:btih:... 或 https://.../file.torrent"
                    value={source}
                    onChange={(e) => {
                      setSource(e.target.value);
                      setTorrentBase64(null);
                      setPickedFileName('');
                    }}
                    style={{ flex: 1 }}
                  />
                  <button
                    type="button"
                    className="btn"
                    onClick={() => fileInputRef.current?.click()}
                  >
                    <Upload size={14} /> 選 .torrent 檔
                  </button>
                  <input
                    ref={fileInputRef}
                    type="file"
                    accept=".torrent"
                    style={{ display: 'none' }}
                    onChange={(e) => {
                      const f = e.target.files?.[0];
                      if (f) handleFilePick(f);
                    }}
                  />
                </div>
                {pickedFileName && (
                  <div style={{ fontSize: '12px', color: 'var(--accent-text)', marginTop: '4px' }}>
                    已載入本機種子檔：{pickedFileName}
                  </div>
                )}
                {btDetected && !pickedFileName && (
                  <div
                    style={{
                      display: 'inline-flex',
                      alignItems: 'center',
                      gap: '6px',
                      marginTop: '6px',
                      padding: '3px 9px',
                      borderRadius: '6px',
                      fontSize: '11.5px',
                      background: btDetected.bg,
                      color: btDetected.color,
                      fontWeight: 600,
                    }}
                  >
                    <span>{btDetected.icon} {btDetected.label}</span>
                    <span style={{ color: 'var(--text-muted)', fontWeight: 400 }}>· {btDetected.hint}</span>
                  </div>
                )}
              </div>

              <div style={{ display: 'flex', gap: '10px', alignItems: 'flex-end', flexWrap: 'wrap' }}>
                <div className="form-field" style={{ flex: 1, minWidth: '240px', marginBottom: 0 }}>
                  <label className="form-label">儲存目錄</label>
                  <div style={{ display: 'flex', gap: '6px' }}>
                    <input
                      type="text"
                      className="input-control mono"
                      value={saveDir}
                      onChange={(e) => setSaveDir(e.target.value)}
                    />
                    <button type="button" className="btn btn-icon" onClick={() => void handlePickFolder()}>
                      <FolderOpen size={14} />
                    </button>
                  </div>
                </div>

                <div className="form-field" style={{ width: '170px', marginBottom: 0 }}>
                  <label className="form-label">做種分享率上限</label>
                  <select
                    className="input-control"
                    value={String(seedRatioLimit)}
                    onChange={(e) => setSeedRatioLimit(Number(e.target.value))}
                  >
                    <option value="0">0.0（下載完即停）</option>
                    <option value="0.5">0.5 倍</option>
                    <option value="1">1.0 倍</option>
                    <option value="2">2.0 倍</option>
                    <option value="-1">不限（持續做種）</option>
                  </select>
                </div>

                <button
                  type="button"
                  className="btn"
                  disabled={probing || (!source.trim() && !torrentBase64)}
                  onClick={() => void handleProbe()}
                >
                  <Search size={14} /> {probing ? '解析中...' : '解析挑檔'}
                </button>
              </div>

              {errorMsg && (
                <div
                  style={{
                    padding: '9px 12px',
                    borderRadius: '8px',
                    background: 'rgba(255, 69, 58, 0.12)',
                    border: '1px solid rgba(255, 69, 58, 0.35)',
                    color: 'var(--status-danger)',
                    fontSize: '12px',
                  }}
                >
                  {errorMsg}
                </div>
              )}

              {probeResult && (
                <div
                  style={{
                    border: '1px solid var(--border-subtle)',
                    borderRadius: '10px',
                    padding: '10px',
                    background: 'var(--bg-surface)',
                    display: 'flex',
                    flexDirection: 'column',
                    gap: '8px',
                  }}
                >
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
                    <div>
                      <div style={{ fontWeight: 700, fontSize: '13px' }}>{probeResult.name}</div>
                      <div style={{ fontSize: '11.5px', color: 'var(--text-muted)' }}>
                        已選 {selectedFiles.size} / {probeResult.files.length} 個檔案 · 合計 {formatBytes(selectedBytes)}
                      </div>
                    </div>
                    <div style={{ display: 'flex', gap: '5px' }}>
                      <button
                        type="button"
                        className="btn"
                        style={{ height: '26px', fontSize: '11.5px' }}
                        onClick={() => setSelectedFiles(new Set(probeResult.files.map((f) => f.id)))}
                      >
                        <CheckSquare size={12} /> 全選
                      </button>
                      <button
                        type="button"
                        className="btn"
                        style={{ height: '26px', fontSize: '11.5px' }}
                        onClick={() =>
                          setSelectedFiles(
                            new Set(
                              probeResult.files
                                .filter((f) => /\.(mp4|mkv|avi|mov|webm|ts|iso)$/i.test(f.name))
                                .map((f) => f.id),
                            ),
                          )
                        }
                      >
                        僅選影片
                      </button>
                      <button
                        type="button"
                        className="btn"
                        style={{ height: '26px', fontSize: '11.5px' }}
                        onClick={() =>
                          setSelectedFiles(
                            new Set(
                              probeResult.files
                                .filter((f) => f.length >= 1024 * 1024)
                                .map((f) => f.id),
                            ),
                          )
                        }
                      >
                        排除 &lt;1MB 小檔
                      </button>
                    </div>
                  </div>

                  <div style={{ maxHeight: '210px', overflowY: 'auto', display: 'flex', flexDirection: 'column', gap: '4px' }}>
                    {probeResult.files.map((f) => {
                      const checked = selectedFiles.has(f.id);
                      return (
                        <label
                          key={f.id}
                          style={{
                            display: 'flex',
                            alignItems: 'center',
                            justifyContent: 'space-between',
                            gap: '8px',
                            padding: '5px 8px',
                            borderRadius: '6px',
                            background: checked ? 'var(--accent-soft)' : 'transparent',
                            cursor: 'pointer',
                            fontSize: '12px',
                          }}
                        >
                          <div style={{ display: 'flex', alignItems: 'center', gap: '8px', minWidth: 0 }}>
                            <input
                              type="checkbox"
                              checked={checked}
                              onChange={() => {
                                const next = new Set(selectedFiles);
                                if (checked) next.delete(f.id);
                                else next.add(f.id);
                                setSelectedFiles(next);
                              }}
                            />
                            <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                              {f.name}
                            </span>
                          </div>
                          <span className="num-tabular" style={{ color: 'var(--text-muted)', flexShrink: 0 }}>
                            {formatBytes(f.length)}
                          </span>
                        </label>
                      );
                    })}
                  </div>
                </div>
              )}

              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: '8px', marginTop: '4px' }}>
                <button type="button" className="btn" onClick={onClose}>
                  取消
                </button>
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={adding || (!source.trim() && !torrentBase64)}
                  onClick={() => void handleAddTorrent()}
                >
                  <Magnet size={14} /> {adding ? '加入中...' : '開始 BT 下載'}
                </button>
              </div>
            </>
          )}

          {tab === 'tasks' && (
            <>
              <div
                style={{
                  display: 'flex',
                  justifyContent: 'space-between',
                  alignItems: 'center',
                  gap: '10px',
                  flexWrap: 'wrap',
                  padding: '7px 10px',
                  borderRadius: '8px',
                  background: 'var(--bg-surface)',
                  border: '1px solid var(--border-subtle)',
                  fontSize: '12px',
                }}
              >
                <div className="num-tabular" style={{ display: 'flex', alignItems: 'center', gap: '14px', fontWeight: 600 }}>
                  <span style={{ color: 'var(--accent-text)', display: 'inline-flex', alignItems: 'center', gap: '4px' }}>
                    <ArrowDown size={13} /> 總下載：{formatSpeed(totalDownBps)}
                  </span>
                  <span style={{ color: '#30d158', display: 'inline-flex', alignItems: 'center', gap: '4px' }}>
                    <ArrowUp size={13} /> 總上傳：{formatSpeed(totalUpBps)}
                  </span>
                </div>
                <div style={{ display: 'flex', alignItems: 'center', gap: '10px' }}>
                  <label style={{ display: 'flex', alignItems: 'center', gap: '5px', cursor: 'pointer', color: 'var(--text-muted)', fontSize: '11.5px' }}>
                    <input
                      type="checkbox"
                      checked={deleteFilesFlag}
                      onChange={(e) => setDeleteFilesFlag(e.target.checked)}
                    />
                    刪除時同步刪檔
                  </label>
                  <button
                    type="button"
                    className="btn btn-primary"
                    style={{ height: '26px', fontSize: '11.5px' }}
                    onClick={() => setTab('add')}
                  >
                    <Plus size={12} /> 新增
                  </button>
                </div>
              </div>

              {torrents.length === 0 ? (
                <div style={{ textAlign: 'center', padding: '42px 16px', color: 'var(--text-muted)' }}>
                  <Magnet size={30} style={{ opacity: 0.45, marginBottom: '8px' }} />
                  <div style={{ fontSize: '13.5px', fontWeight: 600, color: 'var(--text-primary)' }}>
                    尚無 BT 種子或磁力下載任務
                  </div>
                  <div style={{ fontSize: '12px', marginTop: '4px' }}>
                    點擊右上角「新增種子 / 磁力」，或直接於主視窗按 Ctrl+V 貼上 magnet: 連結
                  </div>
                </div>
              ) : (
                <div style={{ display: 'flex', flexDirection: 'column', gap: '8px', maxHeight: '460px', overflowY: 'auto' }}>
                  {torrents.map((t) => {
                    const pct = t.totalBytes > 0 ? Math.min(100, (t.downloadedBytes / t.totalBytes) * 100) : 0;
                    const isLive = t.state === 'live' || t.state === 'initializing';
                    const isExpanded = expandedId === t.id;
                    return (
                      <div
                        key={t.id}
                        style={{
                          border: '1px solid var(--border-subtle)',
                          borderRadius: '10px',
                          padding: '10px 12px',
                          background: 'var(--bg-surface)',
                          display: 'flex',
                          flexDirection: 'column',
                          gap: '6px',
                        }}
                      >
                        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px' }}>
                          <div
                            style={{ display: 'flex', alignItems: 'center', gap: '6px', minWidth: 0, cursor: 'pointer', flex: 1 }}
                            onClick={() => setExpandedId(isExpanded ? null : t.id)}
                          >
                            {isExpanded ? <ChevronDown size={14} /> : <ChevronRight size={14} />}
                            <span
                              style={{
                                fontSize: '10px',
                                fontWeight: 700,
                                padding: '1px 5px',
                                borderRadius: '4px',
                                background: 'rgba(191, 90, 242, 0.18)',
                                color: '#bf5af2',
                                flexShrink: 0,
                              }}
                            >
                              BT
                            </span>
                            <span style={{ fontWeight: 600, fontSize: '13px', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                              {t.name}
                            </span>
                          </div>

                          <div style={{ display: 'flex', alignItems: 'center', gap: '4px', flexShrink: 0 }}>
                            {isLive ? (
                              <button
                                type="button"
                                className="btn btn-icon"
                                title="暫停"
                                onClick={() =>
                                  void fluxClient
                                    .btPause(t.id)
                                    .then(() => fluxClient.btList().then(setTorrents))
                                    .catch((e) => showToast(`暫停失敗：${String(e)}`, 'error'))
                                }
                              >
                                <Pause size={13} />
                              </button>
                            ) : (
                              <button
                                type="button"
                                className="btn btn-icon btn-primary"
                                title="開始 / 繼續"
                                onClick={() =>
                                  void fluxClient
                                    .btResume(t.id)
                                    .then(() => fluxClient.btList().then(setTorrents))
                                    .catch((e) => showToast(`繼續失敗：${String(e)}`, 'error'))
                                }
                              >
                                <Play size={13} />
                              </button>
                            )}
                            <button
                              type="button"
                              className="btn btn-icon"
                              title="開啟儲存資料夾"
                              onClick={() =>
                                void fluxClient
                                  .btOpenFolder(t.id)
                                  .catch((e) => showToast(`開啟資料夾失敗：${String(e)}`, 'error'))
                              }
                            >
                              <FolderOpen size={13} />
                            </button>
                            <button
                              type="button"
                              className="btn btn-icon btn-danger-soft"
                              title={deleteFilesFlag ? '移除任務並刪除檔案' : '僅移除任務'}
                              onClick={() =>
                                void fluxClient
                                  .btDelete(t.id, deleteFilesFlag)
                                  .then(() => fluxClient.btList().then(setTorrents))
                                  .catch((e) => showToast(`刪除失敗：${String(e)}`, 'error'))
                              }
                            >
                              <Trash2 size={13} />
                            </button>
                          </div>
                        </div>

                        <div className="progress-track" style={{ height: '6px' }}>
                          <div
                            className={`progress-fill ${t.finished ? 'completed' : t.state === 'paused' ? 'paused' : t.state === 'error' ? 'error' : ''}`}
                            style={{ width: `${pct.toFixed(1)}%` }}
                          />
                        </div>

                        <div
                          className="num-tabular"
                          style={{
                            display: 'flex',
                            justifyContent: 'space-between',
                            flexWrap: 'wrap',
                            gap: '8px',
                            fontSize: '11.5px',
                            color: 'var(--text-muted)',
                          }}
                        >
                          <span>
                            {formatBytes(t.downloadedBytes)} / {t.totalBytes > 0 ? formatBytes(t.totalBytes) : '解析中'} ({pct.toFixed(1)}%)
                          </span>
                          <span style={{ display: 'inline-flex', alignItems: 'center', gap: '10px' }}>
                            <span style={{ color: 'var(--accent-text)', display: 'inline-flex', alignItems: 'center', gap: '2px' }}>
                              <ArrowDown size={11} /> {formatSpeed(t.downloadSpeedBps)}
                            </span>
                            <span style={{ color: '#30d158', display: 'inline-flex', alignItems: 'center', gap: '2px' }}>
                              <ArrowUp size={11} /> {formatSpeed(t.uploadSpeedBps)}
                            </span>
                            <span>Peers: {t.peersLive}/{t.peersSeen}</span>
                            <span>分享率: {t.seedRatio.toFixed(2)}</span>
                            {t.etaSeconds !== null && <span>剩 {formatEta(t.etaSeconds)}</span>}
                          </span>
                        </div>

                        {t.error && (
                          <div style={{ fontSize: '11.5px', color: 'var(--status-danger)' }}>
                            錯誤：{t.error}
                          </div>
                        )}

                        {isExpanded && t.files.length > 0 && (
                          <div
                            style={{
                              marginTop: '4px',
                              paddingTop: '8px',
                              borderTop: '1px solid var(--border-subtle)',
                              display: 'flex',
                              flexDirection: 'column',
                              gap: '4px',
                              maxHeight: '160px',
                              overflowY: 'auto',
                            }}
                          >
                            {t.files.map((f) => {
                              const fpct = f.length > 0 ? Math.min(100, (f.downloadedBytes / f.length) * 100) : 0;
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
                                  }}
                                >
                                  <div style={{ display: 'flex', alignItems: 'center', gap: '6px', minWidth: 0 }}>
                                    <input
                                      type="checkbox"
                                      checked={f.included}
                                      onChange={() => void toggleLiveFile(t, f.id)}
                                    />
                                    <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                                      {f.name}
                                    </span>
                                  </div>
                                  <span className="num-tabular" style={{ color: 'var(--text-muted)', flexShrink: 0 }}>
                                    {formatBytes(f.downloadedBytes)} / {formatBytes(f.length)} ({fpct.toFixed(0)}%)
                                  </span>
                                </label>
                              );
                            })}
                          </div>
                        )}
                      </div>
                    );
                  })}
                </div>
              )}
            </>
          )}

          {tab === 'settings' && (
            <div style={{ display: 'flex', flexDirection: 'column', gap: '12px' }}>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: '12px' }}>
                <div className="form-field">
                  <label className="form-label">BT 全域下載限速（KB/s，0 = 不限）</label>
                  <input
                    type="number"
                    min={0}
                    className="input-control mono"
                    value={Math.round(btSettings.downloadLimitBps / 1024)}
                    onChange={(e) =>
                      setBtSettings({
                        ...btSettings,
                        downloadLimitBps: Math.max(0, Number(e.target.value) || 0) * 1024,
                      })
                    }
                  />
                </div>
                <div className="form-field">
                  <label className="form-label">BT 全域上傳限速（KB/s，0 = 不限）</label>
                  <input
                    type="number"
                    min={0}
                    className="input-control mono"
                    value={Math.round(btSettings.uploadLimitBps / 1024)}
                    onChange={(e) =>
                      setBtSettings({
                        ...btSettings,
                        uploadLimitBps: Math.max(0, Number(e.target.value) || 0) * 1024,
                      })
                    }
                  />
                </div>
              </div>

              <div className="form-field">
                <label className="form-label">預設做種分享率上限</label>
                <select
                  className="input-control"
                  value={String(btSettings.seedRatioLimit)}
                  onChange={(e) =>
                    setBtSettings({ ...btSettings, seedRatioLimit: Number(e.target.value) })
                  }
                >
                  <option value="0">0.0（下載完自動停止做種，不佔頻寬）</option>
                  <option value="0.5">0.5 倍</option>
                  <option value="1">1.0 倍</option>
                  <option value="2">2.0 倍</option>
                  <option value="-1">不限（持續做種）</option>
                </select>
              </div>

              <label style={{ display: 'flex', alignItems: 'center', gap: '8px', fontSize: '12.5px', cursor: 'pointer' }}>
                <input
                  type="checkbox"
                  checked={btSettings.autoCreateSubfolder !== false}
                  onChange={(e) =>
                    setBtSettings({ ...btSettings, autoCreateSubfolder: e.target.checked })
                  }
                />
                多檔案／無外層目錄種子自動以種子名稱建立專屬子資料夾（防止檔案散落桌面）
              </label>

              <label style={{ display: 'flex', alignItems: 'center', gap: '8px', fontSize: '12.5px', cursor: 'pointer' }}>
                <input
                  type="checkbox"
                  checked={btSettings.usePublicTrackers}
                  onChange={(e) =>
                    setBtSettings({ ...btSettings, usePublicTrackers: e.target.checked })
                  }
                />
                自動附加精選公開 Trackers（加速冷門磁力連結找種與解析中繼資料）
              </label>

              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: '10px',
                  padding: '8px 10px',
                  borderRadius: '8px',
                  border: '1px solid var(--border-subtle)',
                  background: 'var(--bg-surface)',
                }}
              >
                <div style={{ fontSize: '12px', color: 'var(--text-secondary)' }}>
                  雙擊電腦中的 <span className="mono">.torrent</span> 種子檔時預設使用 FluxGet 開啟
                </div>
                <button
                  type="button"
                  className="btn"
                  disabled={associatingTorrent}
                  onClick={() => {
                    setAssociatingTorrent(true);
                    void fluxClient
                      .registerTorrentAssociation()
                      .then((ok) => {
                        setTorrentAssociated(ok);
                        showToast('已成功將 FluxGet 設為 .torrent 預設開啟程式', 'success');
                      })
                      .catch((err) => {
                        showToast(`設定關聯失敗：${String(err)}`, 'error');
                      })
                      .finally(() => setAssociatingTorrent(false));
                  }}
                >
                  {torrentAssociated ? '✅ 已設為預設開啟程式' : '🔗 設為 .torrent 預設程式'}
                </button>
              </div>

              <div className="form-field">
                <label className="form-label">自訂額外 Trackers 清單（每行一筆 udp:// 或 https://）</label>
                <textarea
                  rows={4}
                  className="input-control mono"
                  style={{ height: 'auto', padding: '8px 10px', fontSize: '11.5px', resize: 'vertical' }}
                  placeholder={'udp://tracker.example.org:1337/announce\nhttps://tracker.example.com:443/announce'}
                  value={customTrackersText}
                  onChange={(e) => setCustomTrackersText(e.target.value)}
                />
              </div>

              <div style={{ display: 'flex', justifyContent: 'flex-end', gap: '8px', marginTop: '6px' }}>
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={savingSettings}
                  onClick={() => void handleSaveSettings()}
                >
                  <RefreshCw size={13} /> {savingSettings ? '套用中...' : '儲存並立即套用'}
                </button>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
