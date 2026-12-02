import React, { useEffect, useState } from 'react';
import {
  Activity,
  AlertTriangle,
  CheckCircle2,
  Cpu,
  ExternalLink,
  FolderOpen,
  Minimize2,
  Pause,
  Play,
  ShieldAlert,
  Sliders,
  Terminal,
  X,
  Zap,
} from 'lucide-react';
import { fluxClient, isTauriRuntime } from '../../ipc/client';
import type { FileHashesResult } from '../../ipc/types';
import { useDownloadStore } from '../../stores/useDownloadStore';
import {
  formatBytes,
  formatEta,
  formatLogTime,
  formatPercent,
  formatSpeed,
  statusLabel,
} from '../../utils/format';
import { SegmentMapCanvas } from './SegmentMapCanvas';
import { SpeedChartCanvas } from './SpeedChartCanvas';

type InspectorTab = 'overview' | 'workers' | 'logs' | 'tuning';

export const TaskInspectorPanel: React.FC = () => {
  const inspectedTaskId = useDownloadStore((s) => s.inspectedTaskId);
  const inspectorMode = useDownloadStore((s) => s.inspectorMode);
  const tasks = useDownloadStore((s) => s.tasks);
  const detail = useDownloadStore((s) => s.inspectedDetail);
  const selectInspectedTask = useDownloadStore((s) => s.selectInspectedTask);
  const setInspectorMode = useDownloadStore((s) => s.setInspectorMode);
  const pauseTask = useDownloadStore((s) => s.pauseTask);
  const resumeTask = useDownloadStore((s) => s.resumeTask);
  const updateTaskTuning = useDownloadStore((s) => s.updateTaskTuning);
  const showToast = useDownloadStore((s) => s.showToast);

  const task = tasks.find((t) => t.id === inspectedTaskId) ?? null;

  const [tab, setTab] = useState<InspectorTab>('overview');
  const [draftThreads, setDraftThreads] = useState<number>(16);
  const [draftForce, setDraftForce] = useState<boolean>(false);
  const [draftSpeedMb, setDraftSpeedMb] = useState<number>(0);
  const [hashes, setHashes] = useState<FileHashesResult | null>(null);
  const [computingHashes, setComputingHashes] = useState(false);
  const [hashErr, setHashErr] = useState<string | null>(null);
  const [expectedHashInput, setExpectedHashInput] = useState('');

  useEffect(() => {
    setHashes(null);
    setHashErr(null);
    setExpectedHashInput('');
  }, [inspectedTaskId]);
  const [drawerHeight, setDrawerHeight] = useState<number>(() => {
    try {
      const saved = Number(localStorage.getItem('fluxget_inspector_height'));
      return saved >= 210 && saved <= 720 ? saved : 315;
    } catch {
      return 315;
    }
  });

  const startResizeDrawer = (e: React.MouseEvent) => {
    e.preventDefault();
    const startY = e.clientY;
    const startH = drawerHeight;
    const onMove = (ev: MouseEvent) => {
      const maxH = Math.max(260, Math.floor(window.innerHeight * 0.68));
      const next = Math.min(maxH, Math.max(210, startH + (startY - ev.clientY)));
      setDrawerHeight(next);
      try {
        localStorage.setItem('fluxget_inspector_height', String(next));
      } catch {
        // ignore
      }
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  useEffect(() => {
    if (task) {
      setDraftThreads(task.configuredMaxConnections);
      setDraftForce(task.forceMaxConnections);
      setDraftSpeedMb(
        task.speedLimitBps > 0 ? Math.round((task.speedLimitBps / 1_048_576) * 10) / 10 : 0,
      );
    }
  }, [task?.id, task?.configuredMaxConnections, task?.forceMaxConnections, task?.speedLimitBps]);

  if (!task) return null;

  const isRunning =
    task.status === 'downloading' || task.status === 'probing' || task.status === 'verifying';
  const canResume = task.status === 'paused' || task.status === 'error';

  const handleApplyTuning = async () => {
    await updateTaskTuning(task.id, {
      maxConnections: draftThreads,
      forceMaxConnections: draftForce,
      speedLimitBps: Math.round(draftSpeedMb * 1_048_576),
    });
  };

  const innerContent = (
    <>
      <div className="inspector-header">
        <div className="inspector-header-top">
          <div style={{ display: 'flex', alignItems: 'center', gap: '10px', minWidth: 0, flex: 1 }}>
            <span
              className={`badge ${
                task.status === 'completed'
                  ? 'badge-success'
                  : task.status === 'error'
                    ? 'badge-danger'
                    : task.status === 'paused'
                      ? 'badge-warning'
                      : 'badge-accent'
              }`}
            >
              {statusLabel(task.status)}
            </span>
            <strong
              style={{
                fontSize: '13.5px',
                whiteSpace: 'nowrap',
                overflow: 'hidden',
                textOverflow: 'ellipsis',
                minWidth: 0,
              }}
              title={task.filename}
            >
              {task.filename}
            </strong>
            <span
              className="num-tabular"
              style={{ fontSize: '12px', color: 'var(--text-secondary)', whiteSpace: 'nowrap', flexShrink: 0 }}
            >
              {formatBytes(task.downloadedBytes)} / {formatBytes(task.totalBytes)} (
              {formatPercent(task.downloadedBytes, task.totalBytes)})
            </span>
            {isRunning && (
              <span className="badge badge-accent num-tabular">
                <Zap size={11} /> ↓ {formatSpeed(task.speedBps)} · 剩餘 {formatEta(task.etaSeconds)}
              </span>
            )}
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexShrink: 0 }}>
            {task.status === 'completed' && isTauriRuntime() && (
              <>
                <button
                  type="button"
                  className="btn btn-primary"
                  style={{ height: '28px', padding: '0 10px', whiteSpace: 'nowrap' }}
                  onClick={() =>
                    void fluxClient
                      .openTaskFile(task.id)
                      .catch((e) => showToast(`開啟檔案失敗：${String(e)}`, 'error'))
                  }
                  title="開啟下載檔案"
                >
                  <ExternalLink size={13} /> 開啟檔案
                </button>
                <button
                  type="button"
                  className="btn"
                  style={{ height: '28px', padding: '0 10px', whiteSpace: 'nowrap' }}
                  onClick={() =>
                    void fluxClient
                      .revealTaskInFolder(task.id)
                      .catch((e) => showToast(`開啟資料夾失敗：${String(e)}`, 'error'))
                  }
                  title="開啟所在資料夾"
                >
                  <FolderOpen size={13} /> 資料夾
                </button>
              </>
            )}

            {isRunning ? (
              <button
                type="button"
                className="btn"
                style={{ height: '28px', padding: '0 10px', whiteSpace: 'nowrap' }}
                onClick={() => void pauseTask(task.id)}
                title="暫停任務"
              >
                <Pause size={13} /> 暫停
              </button>
            ) : canResume ? (
              <button
                type="button"
                className="btn btn-primary"
                style={{ height: '28px', padding: '0 10px', whiteSpace: 'nowrap' }}
                onClick={() => void resumeTask(task.id)}
                title="繼續斷點下載"
              >
                <Play size={13} /> 繼續
              </button>
            ) : null}

            <button
              type="button"
              className="btn btn-icon btn-ghost"
              onClick={() => setInspectorMode(inspectorMode === 'drawer' ? 'floating' : 'drawer')}
              title={
                inspectorMode === 'drawer'
                  ? '彈出為 IDM 風格獨立監控視窗'
                  : '收回至主視窗底部抽屜'
              }
            >
              {inspectorMode === 'drawer' ? <ExternalLink size={14} /> : <Minimize2 size={14} />}
            </button>

            <button
              type="button"
              className="btn btn-icon btn-ghost"
              onClick={() => void selectInspectedTask(null)}
              title="關閉監控面板"
            >
              <X size={15} />
            </button>
          </div>
        </div>

        <div className="inspector-header-tabs">
          <div className="inspector-tabs">
            <button
              type="button"
              id="inspector-tab-overview"
              className={`inspector-tab ${tab === 'overview' ? 'active' : ''}`}
              onClick={() => setTab('overview')}
            >
              <Activity size={13} /> 分段地圖與速度
            </button>
            <button
              type="button"
              id="inspector-tab-workers"
              className={`inspector-tab ${tab === 'workers' ? 'active' : ''}`}
              onClick={() => setTab('workers')}
            >
              <Cpu size={13} /> 線程明細 ({task.activeConnections}/{task.effectiveMaxConnections})
            </button>
            <button
              type="button"
              id="inspector-tab-logs"
              className={`inspector-tab ${tab === 'logs' ? 'active' : ''}`}
              onClick={() => setTab('logs')}
            >
              <Terminal size={13} /> 協定與防封鎖日誌 ({detail?.logs.length ?? 0})
            </button>
            <button
              type="button"
              id="inspector-tab-tuning"
              className={`inspector-tab ${tab === 'tuning' ? 'active' : ''}`}
              onClick={() => setTab('tuning')}
            >
              <Sliders size={13} /> 即時調校 / SHA-256
            </button>
          </div>
        </div>
      </div>

      <div className="inspector-body">
        {task.antiBanTriggered && task.antiBanNote && (
          <div className="alert-banner warning" style={{ marginBottom: '10px' }}>
            <ShieldAlert size={15} style={{ flexShrink: 0, marginTop: '1px' }} />
            <div>
              <strong>防封鎖自適應保護運作中：</strong> {task.antiBanNote}
            </div>
          </div>
        )}

        {tab === 'overview' && (
          <div className="inspector-split-grid">
            <div className="panel-box">
              <div className="panel-box-header">
                <span>
                  {task.mediaOptions
                    ? '影音串流寫入分佈 (yt-dlp / ffmpeg)'
                    : '即時位元組分段地圖 (NTFS 零合併直接偏移寫入)'}
                </span>
                <span className="num-tabular" style={{ color: 'var(--accent-text)' }}>
                  {task.mediaOptions
                    ? `影音核心 (${task.mediaOptions.extractor || 'yt-dlp'})`
                    : `動態切分支援：${task.dynamicSplitsCount} 次 · 總分段：${task.segments.length}`}
                </span>
              </div>
              <SegmentMapCanvas
                totalBytes={task.totalBytes}
                downloadedBytes={task.downloadedBytes}
                status={task.status}
                segments={task.segments}
                variant="grid"
                height={inspectorMode === 'floating' ? 185 : 108}
              />
              <div className="legend-row">
                <span>
                  <i className="legend-swatch" style={{ background: 'var(--status-success)' }} />
                  已落盤區塊
                </span>
                <span>
                  <i className="legend-swatch" style={{ background: 'var(--kinetic-beam-to)' }} />
                  高速寫入游標
                </span>
                <span>
                  <i className="legend-swatch" style={{ background: 'var(--status-bt)' }} />
                  Work-Stealing 動態支援
                </span>
                <span>
                  <i className="legend-swatch" style={{ background: 'var(--status-warning)' }} />
                  退避重試中
                </span>
                <span style={{ marginLeft: 'auto' }} className="mono">
                  {task.supportsRange ? 'HTTP 206 Range 支援' : 'HTTP 200 單線串流'}
                </span>
              </div>
            </div>

            <div className="panel-box">
              <div className="panel-box-header">
                <span>60 秒吞吐量曲線</span>
                <span className="num-tabular" style={{ color: 'var(--accent-text)' }}>
                  目前 {formatSpeed(task.speedBps)}
                </span>
              </div>
              <SpeedChartCanvas
                history={detail?.speedHistory ?? []}
                currentSpeedBps={task.speedBps}
                height={inspectorMode === 'floating' ? 185 : 108}
              />
              <div
                style={{
                  display: 'flex',
                  justifyContent: 'space-between',
                  fontSize: '11.5px',
                  color: 'var(--text-muted)',
                }}
              >
                <span>來源網域：{task.domain}</span>
                <span className="mono">
                  {task.mediaOptions
                    ? `影音核心 (${task.mediaOptions.extractor || 'yt-dlp'})`
                    : `Sparse: ${task.sparseAllocated ? '已啟用 (.fluxpart)' : '待配置'}`}
                </span>
              </div>
            </div>
          </div>
        )}

        {tab === 'workers' && (
          <div className="panel-box" style={{ padding: 0, overflow: 'hidden' }}>
            <div style={{ maxHeight: inspectorMode === 'floating' ? '470px' : '225px', overflowY: 'auto' }}>
              <table className="worker-table num-tabular">
                <thead>
                  <tr>
                    <th style={{ width: '74px' }}>線程編號</th>
                    <th>負責位元組區間 (Byte Range)</th>
                    <th style={{ width: '145px' }}>區段進度</th>
                    <th style={{ width: '105px' }}>單線速度</th>
                    <th style={{ width: '72px' }}>重試</th>
                    <th style={{ width: '175px' }}>連線狀態</th>
                  </tr>
                </thead>
                <tbody>
                  {task.segments.length === 0 ? (
                    <tr>
                      <td colSpan={6} style={{ textAlign: 'center', padding: '24px', color: 'var(--text-muted)' }}>
                        尚未建立分段，等待任務啟動探測...
                      </td>
                    </tr>
                  ) : (
                    task.segments.map((seg) => {
                      const segTotal = Math.max(1, seg.endOffset - seg.startOffset);
                      const segDone = Math.max(0, seg.currentOffset - seg.startOffset);
                      const pct = seg.endOffset > seg.startOffset ? ((segDone / segTotal) * 100).toFixed(1) : '—';
                      return (
                        <tr key={seg.id}>
                          <td className="mono" style={{ fontWeight: 600 }}>
                            #{seg.id}
                          </td>
                          <td className="mono" style={{ color: 'var(--text-secondary)' }}>
                            {formatBytes(seg.startOffset)} → {formatBytes(seg.endOffset)}
                          </td>
                          <td>
                            {formatBytes(segDone)} ({pct}%)
                          </td>
                          <td style={{ color: seg.speedBps > 0 ? 'var(--accent-text)' : 'var(--text-muted)' }}>
                            {seg.speedBps > 0 ? formatSpeed(seg.speedBps) : '—'}
                          </td>
                          <td>{seg.retries}</td>
                          <td>
                            <span
                              className={`badge ${
                                seg.state === 'completed'
                                  ? 'badge-success'
                                  : seg.state === 'backingOff' || seg.state === 'error'
                                    ? 'badge-warning'
                                    : seg.state === 'downloading' || seg.state === 'stealing'
                                      ? 'badge-accent'
                                      : ''
                              }`}
                            >
                              {seg.statusDetail}
                            </span>
                          </td>
                        </tr>
                      );
                    })
                  )}
                </tbody>
              </table>
            </div>
          </div>
        )}

        {tab === 'logs' && (
          <div
            className="log-list"
            style={{
              maxHeight: inspectorMode === 'floating' ? '470px' : '225px',
              overflowY: 'auto',
            }}
          >
            {(detail?.logs ?? []).length === 0 ? (
              <div style={{ color: 'var(--text-muted)', padding: '16px' }}>暫無協定交握日誌...</div>
            ) : (
              [...(detail?.logs ?? [])].reverse().map((entry) => (
                <div key={entry.seq} className={`log-entry ${entry.level}`}>
                  <span style={{ color: 'var(--text-muted)', flexShrink: 0 }}>
                    [{formatLogTime(entry.timestampMs)}]
                  </span>
                  <span
                    style={{
                      fontWeight: 600,
                      minWidth: '88px',
                      color: 'var(--accent-text)',
                      flexShrink: 0,
                    }}
                  >
                    {entry.source}
                  </span>
                  <span style={{ wordBreak: 'break-all' }}>{entry.message}</span>
                </div>
              ))
            )}
          </div>
        )}

        {tab === 'tuning' && (
          <div className="inspector-split-grid">
            <div className="panel-box">
              <div className="panel-box-header">
                <span>單任務動態線程與限速調校 (不中斷現有連線)</span>
                <span className="badge badge-accent num-tabular">設定 {draftThreads} 線程</span>
              </div>

              <div className="form-field">
                <label>
                  <span>最大併發線程數 (1 ～ 64)</span>
                  <span className="num-tabular">{draftThreads} 條連線</span>
                </label>
                <input
                  type="range"
                  min={1}
                  max={64}
                  value={draftThreads}
                  onChange={(e) => setDraftThreads(Number(e.target.value))}
                  className="range-slider"
                />
                <div style={{ display: 'flex', gap: '6px', marginTop: '4px' }}>
                  {[4, 8, 16, 32, 64].map((preset) => (
                    <button
                      key={preset}
                      type="button"
                      className={`btn ${draftThreads === preset ? 'btn-primary' : ''}`}
                      style={{ height: '24px', padding: '0 8px', fontSize: '11.5px' }}
                      onClick={() => setDraftThreads(preset)}
                    >
                      {preset} 線程
                    </button>
                  ))}
                </div>
              </div>

              {draftThreads > 32 && (
                <div className="alert-banner warning">
                  <AlertTriangle size={14} style={{ flexShrink: 0, marginTop: '2px' }} />
                  <span>
                    超過 32 線程屬於極限併發模式；若目標網站設有嚴格防火牆，FluxGet 將透過階梯升檔與
                    429 自動煞車保護您的家用 IP。
                  </span>
                </div>
              )}

              <div className="form-row-2" style={{ alignItems: 'end' }}>
                <div className="form-field">
                  <label>單任務速度上限 (MB/s，0 為不限速)</label>
                  <input
                    type="number"
                    min={0}
                    step={0.5}
                    value={draftSpeedMb}
                    onChange={(e) => setDraftSpeedMb(Math.max(0, Number(e.target.value)))}
                    className="input-control num-tabular"
                  />
                </div>
                <label
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    gap: '7px',
                    fontSize: '12px',
                    cursor: 'pointer',
                    paddingBottom: '7px',
                  }}
                >
                  <input
                    type="checkbox"
                    checked={draftForce}
                    onChange={(e) => setDraftForce(e.target.checked)}
                  />
                  強制開滿線程 (略過檔案大小智慧配額)
                </label>
              </div>

              <div>
                <button type="button" className="btn btn-primary" onClick={() => void handleApplyTuning()}>
                  立即套用至此任務
                </button>
              </div>
            </div>

            <div className="panel-box">
              <div className="panel-box-header">
                <span>多種雜湊演算法一鍵校驗與儲存路徑資訊</span>
                <div style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
                  {task.sha256Verified === true && (
                    <span className="badge badge-success">
                      <CheckCircle2 size={12} /> SHA-256 已驗證
                    </span>
                  )}
                  {task.status === 'completed' && isTauriRuntime() && (
                    <button
                      type="button"
                      className="btn btn-primary"
                      style={{ height: '24px', fontSize: '11px', padding: '0 8px' }}
                      disabled={computingHashes}
                      onClick={() => {
                        setComputingHashes(true);
                        setHashErr(null);
                        void fluxClient
                          .computeTaskHashes(task.id)
                          .then(setHashes)
                          .catch((e) => setHashErr(e instanceof Error ? e.message : String(e)))
                          .finally(() => setComputingHashes(false));
                      }}
                    >
                      {computingHashes ? '計算中...' : '一鍵計算 SHA-256 / SHA-512 / CRC32'}
                    </button>
                  )}
                </div>
              </div>
              <div style={{ fontSize: '12px', color: 'var(--text-secondary)', display: 'grid', gap: '6px' }}>
                <div>
                  <strong>儲存目錄：</strong> <span className="mono">{task.saveDir}</span>
                </div>
                <div>
                  <strong>最終來源：</strong>{' '}
                  <span className="mono" style={{ wordBreak: 'break-all' }}>
                    {task.finalUrl}
                  </span>
                </div>
                <div>
                  <strong>伺服器 ETag：</strong> <span className="mono">{task.etag ?? '未提供'}</span>
                </div>
                <div>
                  <strong>SHA-256：</strong>{' '}
                  <span className="mono" style={{ wordBreak: 'break-all', color: 'var(--accent-text)' }}>
                    {hashes?.sha256 ?? task.computedSha256 ?? (task.status === 'completed' ? '尚未計算' : '下載完成後可計算')}
                  </span>
                </div>
                {hashes && (
                  <>
                    <div>
                      <strong>SHA-512：</strong>{' '}
                      <span className="mono" style={{ wordBreak: 'break-all' }}>{hashes.sha512}</span>
                    </div>
                    <div>
                      <strong>CRC32：</strong>{' '}
                      <span className="mono">{hashes.crc32}</span>
                    </div>
                  </>
                )}
                {hashErr && <div style={{ color: 'var(--status-danger)' }}>{hashErr}</div>}
                {(hashes || task.computedSha256) && (
                  <div style={{ display: 'flex', alignItems: 'center', gap: '8px', marginTop: '4px' }}>
                    <input
                      type="text"
                      placeholder="貼上官方雜湊值自動比對 (SHA-256 / SHA-512 / CRC32)..."
                      value={expectedHashInput}
                      onChange={(e) => setExpectedHashInput(e.target.value)}
                      className="input-control mono"
                      style={{ height: '28px', fontSize: '11.5px', flex: 1 }}
                    />
                    {expectedHashInput.trim() && (() => {
                      const norm = expectedHashInput.trim().toLowerCase();
                      const matched =
                        norm === (hashes?.sha256 ?? task.computedSha256 ?? '').toLowerCase() ||
                        norm === (hashes?.sha512 ?? '').toLowerCase() ||
                        norm === (hashes?.crc32 ?? '').toLowerCase();
                      return (
                        <span className={`badge ${matched ? 'badge-success' : 'badge-danger'}`}>
                          {matched ? '✅ 雜湊完全吻合' : '❌ 雜湊不符'}
                        </span>
                      );
                    })()}
                  </div>
                )}
              </div>
            </div>
          </div>
        )}
      </div>
    </>
  );

  if (inspectorMode === 'floating') {
    return (
      <div className="inspector-floating-backdrop" onClick={() => setInspectorMode('drawer')}>
        <div className="inspector-floating-window" onClick={(e) => e.stopPropagation()}>
          {innerContent}
        </div>
      </div>
    );
  }

  return (
    <section className="inspector-drawer" style={{ height: `${drawerHeight}px` }}>
      <div
        className="inspector-resizer"
        title="上下拖曳調整監控面板高度"
        onMouseDown={startResizeDrawer}
      />
      {innerContent}
    </section>
  );
};
