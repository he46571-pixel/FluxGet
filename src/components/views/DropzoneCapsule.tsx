import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  Check,
  DownloadCloud,
  ExternalLink,
  Maximize2,
  Moon,
  Pause,
  Play,
  Plus,
  Sun,
  Trash2,
  X,
  Zap,
} from 'lucide-react';
import { fluxClient, isMagnetOrTorrentUrl, isMediaPlatformUrl, windowClose } from '../../ipc/client';
import type { DownloadTask, TorrentTaskSnapshot, UploadRecord, WebDavUploadProgress } from '../../ipc/types';
import { formatBytes, formatPercent, formatSpeed, getProgressRatio } from '../../utils/format';
import { detectLinkSource } from '../../utils/linkDetector';
import { btSnapshotToDownloadTask, isBtUnifiedId, parseBtUnifiedId } from '../../utils/unifiedTasks';

type MiniFilter = 'all' | 'download' | 'upload' | 'done';
type MiniStyle = 'apple' | 'fluent';
type MiniTheme = 'dark' | 'light';

function getFileBadge(filename: string): { label: string; bg: string; color: string } {
  const lower = filename.toLowerCase();
  if (/\.(mp4|mkv|webm|mov|avi|m4a|mp3|flv|ts)$/.test(lower)) {
    return { label: 'MEDIA', bg: 'rgba(191, 90, 242, 0.16)', color: '#bf5af2' };
  }
  if (/\.(zip|rar|7z|tar|gz|tgz|bz2|xz)$/.test(lower)) {
    return { label: 'ZIP', bg: 'rgba(255, 159, 10, 0.16)', color: '#ff9f0a' };
  }
  if (/\.(exe|msi|iso|dmg|apk)$/.test(lower)) {
    return { label: 'APP', bg: 'rgba(48, 209, 88, 0.16)', color: '#30d158' };
  }
  return { label: 'FILE', bg: 'rgba(10, 132, 255, 0.16)', color: '#0a84ff' };
}

export const DropzoneCapsule: React.FC = () => {
  const [tasks, setTasks] = useState<DownloadTask[]>([]);
  const [btTasks, setBtTasks] = useState<TorrentTaskSnapshot[]>([]);
  const [uploadRecords, setUploadRecords] = useState<UploadRecord[]>([]);
  const [uploadProgress, setUploadProgress] = useState<WebDavUploadProgress | null>(null);
  const [speedBps, setSpeedBps] = useState(0);
  const [btDownBps, setBtDownBps] = useState(0);
  const [btUpBps, setBtUpBps] = useState(0);
  const [btActiveCount, setBtActiveCount] = useState(0);
  const [activeCount, setActiveCount] = useState(0);
  const [dragOver, setDragOver] = useState(false);
  const [statusHint, setStatusHint] = useState<string | null>(null);

  const [showAdd, setShowAdd] = useState(false);
  const [urlInput, setUrlInput] = useState('');
  const [adding, setAdding] = useState(false);
  const [filter, setFilter] = useState<MiniFilter>('all');

  const [miniStyle, setMiniStyle] = useState<MiniStyle>(() => {
    const saved = localStorage.getItem('fluxget_mini_style') || localStorage.getItem('fluxget_ui_style');
    return saved === 'fluent' ? 'fluent' : 'apple';
  });
  const [miniTheme, setMiniTheme] = useState<MiniTheme>(() => {
    const saved = localStorage.getItem('fluxget_mini_theme');
    return saved === 'light' ? 'light' : 'dark';
  });

  const [winSize, setWinSize] = useState({ w: window.innerWidth, h: window.innerHeight });
  const inputRef = useRef<HTMLInputElement | null>(null);

  const flashHint = (msg: string) => {
    setStatusHint(msg);
    window.setTimeout(() => {
      setStatusHint((prev) => (prev === msg ? null : prev));
    }, 2200);
  };

  useEffect(() => {
    document.documentElement.setAttribute('data-style', miniStyle);
    localStorage.setItem('fluxget_mini_style', miniStyle);
  }, [miniStyle]);

  useEffect(() => {
    document.documentElement.setAttribute('data-theme', miniTheme);
    localStorage.setItem('fluxget_mini_theme', miniTheme);
  }, [miniTheme]);

  useEffect(() => {
    const onResize = () => setWinSize({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  useEffect(() => {
    if (!localStorage.getItem('fluxget_mini_theme')) {
      void fluxClient
        .getSettings()
        .then((s) => {
          setMiniTheme(s.theme === 'light' || s.theme === 'latte' ? 'light' : 'dark');
        })
        .catch(() => {});
    }

    void fluxClient
      .listTasks()
      .then((list) => setTasks(list))
      .catch(() => {});

    let lastCommit = 0;
    let prevSig = '';
    let deferredSnap: { tasks: DownloadTask[]; globalSpeedBps: number; activeTaskCount: number } | null = null;

    const onVisibility = () => {
      if (!document.hidden && deferredSnap) {
        setTasks(deferredSnap.tasks);
        setSpeedBps(deferredSnap.globalSpeedBps);
        setActiveCount(deferredSnap.activeTaskCount);
        deferredSnap = null;
      }
    };
    document.addEventListener('visibilitychange', onVisibility);

    const unsub = fluxClient.subscribeTelemetry(
      (snap) => {
        if (document.hidden) {
          deferredSnap = snap;
          return;
        }
        const sig = snap.tasks.map((t) => `${t.id}:${t.status}`).join('|');
        const now = Date.now();
        if (sig !== prevSig || now - lastCommit >= 500) {
          prevSig = sig;
          lastCommit = now;
          setTasks(snap.tasks);
          setSpeedBps(snap.globalSpeedBps);
          setActiveCount(snap.activeTaskCount);
        }
      },
      () => null,
    );
    const pollExtras = () => {
      if (document.hidden) return;
      void fluxClient
        .btList()
        .then((list) => {
          let active = 0;
          let down = 0;
          let up = 0;
          for (const t of list) {
            if (t.state === 'live' || t.state === 'initializing') {
              active += 1;
              down += t.downloadSpeedBps;
              up += t.uploadSpeedBps;
            }
          }
          setBtTasks(list);
          setBtActiveCount(active);
          setBtDownBps(down);
          setBtUpBps(up);
        })
        .catch(() => {});
      void fluxClient
        .listUploadRecords()
        .then((recs) => setUploadRecords(recs))
        .catch(() => {});
      void fluxClient
        .getWebdavUploadProgress()
        .then((prog) => setUploadProgress(prog))
        .catch(() => {});
    };
    pollExtras();
    const btTimer = window.setInterval(pollExtras, 1800);

    return () => {
      window.clearInterval(btTimer);
      document.removeEventListener('visibilitychange', onVisibility);
      unsub();
    };
  }, []);

  useEffect(() => {
    if (showAdd) {
      window.setTimeout(() => inputRef.current?.focus(), 40);
    }
  }, [showAdd]);

  const allDownloadTasks = useMemo(() => {
    const btUnified = btTasks.map(btSnapshotToDownloadTask);
    return [...btUnified, ...tasks];
  }, [btTasks, tasks]);

  const filteredTasks = useMemo(() => {
    if (filter === 'upload') return [];
    return allDownloadTasks
      .filter((t) => {
        if (filter === 'download') return true;
        if (filter === 'done') return t.status === 'completed';
        return true;
      })
      .slice(0, 30);
  }, [allDownloadTasks, filter]);

  const filteredUploads = useMemo(() => {
    if (filter === 'download') return [];
    return uploadRecords
      .filter((r) => {
        if (filter === 'done') return r.status === 'completed';
        return true;
      })
      .slice(0, 20);
  }, [uploadRecords, filter]);

  const completedCount = useMemo(
    () => tasks.filter((t) => t.status === 'completed').length,
    [tasks],
  );

  const submitUrl = async (raw: string) => {
    const trimmed = raw.trim().split(/\r?\n/)[0]?.trim() || '';
    const isBt = isMagnetOrTorrentUrl(trimmed);
    if (!isBt && !trimmed.startsWith('http://') && !trimmed.startsWith('https://')) {
      flashHint('請輸入有效的 http://、https:// 或 magnet: 網址');
      return;
    }

    setAdding(true);
    try {
      if (isBt) {
        await fluxClient.btAdd({ source: trimmed, startImmediately: true });
        setUrlInput('');
        setShowAdd(false);
        flashHint('已加入 BT／磁力下載佇列！');
      } else if (isMediaPlatformUrl(trimmed)) {
        await fetch('http://127.0.0.1:17890/api/v1/media/intercept', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({
            url: trimmed,
            pageUrl: trimmed,
            title: '',
            headers: {},
            isDirectStream: false,
            mediaType: 'platform',
          }),
        });
        await fluxClient.focusMainWindow();
        setUrlInput('');
        setShowAdd(false);
        flashHint('已傳送至主視窗影音解析');
      } else {
        await fluxClient.addTask({
          url: trimmed,
          startImmediately: true,
        });
        setUrlInput('');
        setShowAdd(false);
        flashHint('已加入下載佇列！');
      }
    } catch {
      flashHint('加入下載失敗');
    } finally {
      setAdding(false);
    }
  };

  const handleToggleAdd = async () => {
    const next = !showAdd;
    setShowAdd(next);
    if (next && !urlInput.trim()) {
      try {
        const clip = (await navigator.clipboard?.readText())?.trim() || '';
        if (
          clip.startsWith('http://') ||
          clip.startsWith('https://') ||
          isMagnetOrTorrentUrl(clip)
        ) {
          setUrlInput(clip);
        }
      } catch {
        // clipboard permission optional
      }
    }
  };

  const handleDrop = async (e: React.DragEvent<HTMLDivElement>) => {
    e.preventDefault();
    setDragOver(false);
    const url =
      e.dataTransfer.getData('text/uri-list') ||
      e.dataTransfer.getData('text/plain') ||
      '';
    await submitUrl(url);
  };

  const handleDelete = async (taskId: string) => {
    try {
      const btId = parseBtUnifiedId(taskId);
      if (btId !== null) {
        await fluxClient.btDelete(btId, false);
        setBtTasks((prev) => prev.filter((t) => t.id !== btId));
      } else {
        await fluxClient.deleteTask(taskId, false);
        setTasks((prev) => prev.filter((t) => t.id !== taskId));
      }
      flashHint('已移除任務');
    } catch {
      flashHint('移除失敗');
    }
  };

  const handlePauseTask = async (taskId: string) => {
    const btId = parseBtUnifiedId(taskId);
    if (btId !== null) {
      await fluxClient.btPause(btId);
    } else {
      await fluxClient.pauseTask(taskId);
    }
  };

  const handleResumeTask = async (taskId: string) => {
    const btId = parseBtUnifiedId(taskId);
    if (btId !== null) {
      await fluxClient.btResume(btId);
    } else {
      await fluxClient.resumeTask(taskId);
    }
  };

  const handleClearCompleted = async () => {
    const doneIds = tasks.filter((t) => t.status === 'completed').map((t) => t.id);
    if (doneIds.length === 0) return;
    try {
      await Promise.all(doneIds.map((id) => fluxClient.deleteTask(id, false)));
      setTasks((prev) => prev.filter((t) => t.status !== 'completed'));
      flashHint(`已清除 ${doneIds.length} 項已完成任務`);
    } catch {
      flashHint('清除失敗');
    }
  };

  const miniDetected = useMemo(() => detectLinkSource(urlInput), [urlInput]);
  const totalDownBps = speedBps + btDownBps;
  const totalUpBps = btUpBps + (uploadProgress?.uploading ? uploadProgress.speedBps : 0);
  const totalActive = activeCount + btActiveCount + (uploadProgress?.uploading ? 1 : 0);

  const isCompactHeight = winSize.h < 190;
  const isCompactWidth = winSize.w < 330;
  const isApple = miniStyle === 'apple';
  const radius = isApple ? '12px' : '6px';
  const cardRadius = isApple ? '10px' : '6px';
  const btnRadius = isApple ? '8px' : '5px';

  return (
    <div
      onDragOver={(e) => {
        e.preventDefault();
        setDragOver(true);
      }}
      onDragLeave={(e) => {
        if (e.currentTarget === e.target) setDragOver(false);
      }}
      onDrop={(e) => void handleDrop(e)}
      style={{
        width: '100vw',
        height: '100vh',
        display: 'flex',
        flexDirection: 'column',
        background: 'var(--bg-app)',
        color: 'var(--text-primary)',
        border: dragOver ? '2px solid var(--accent-primary)' : '1px solid var(--border-strong)',
        borderRadius: radius,
        overflow: 'hidden',
        boxSizing: 'border-box',
        position: 'relative',
      }}
    >
      {/* Drag Overlay */}
      {dragOver && (
        <div
          style={{
            position: 'absolute',
            inset: 0,
            zIndex: 30,
            background: 'rgba(10, 132, 255, 0.9)',
            color: '#ffffff',
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            justifyContent: 'center',
            gap: '6px',
            pointerEvents: 'none',
          }}
        >
          <DownloadCloud size={28} />
          <div style={{ fontWeight: 700, fontSize: '14px' }}>放開立即加入下載佇列</div>
          <div style={{ fontSize: '11.5px', opacity: 0.9 }}>支援一般載點與 YouTube / 串流網址</div>
        </div>
      )}

      {/* Top Bar (Draggable) */}
      <div
        data-tauri-drag-region
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: '6px',
          padding: '8px 10px',
          background: 'var(--bg-sidebar)',
          borderBottom: '1px solid var(--border-subtle)',
          flexShrink: 0,
          cursor: 'grab',
        }}
      >
        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', minWidth: 0, pointerEvents: 'none' }}>
          <div
            style={{
              width: '26px',
              height: '26px',
              borderRadius: btnRadius,
              background: isApple
                ? 'linear-gradient(135deg, #0A84FF 0%, #5E5CE6 100%)'
                : 'linear-gradient(135deg, #0078D4 0%, #005A9E 100%)',
              color: '#ffffff',
              display: 'flex',
              alignItems: 'center',
              justifyContent: 'center',
              flexShrink: 0,
              boxShadow: '0 2px 8px rgba(10, 132, 255, 0.28)',
            }}
          >
            <Zap size={14} />
          </div>
          <div style={{ minWidth: 0 }}>
            <div style={{ display: 'flex', alignItems: 'center', gap: '5px' }}>
              <span
                style={{
                  width: '6px',
                  height: '6px',
                  borderRadius: '999px',
                  background: totalActive > 0 ? '#30d158' : 'var(--text-muted)',
                  flexShrink: 0,
                }}
              />
              <span
                className="num-tabular"
                style={{
                  fontSize: '12px',
                  fontWeight: 700,
                  color: totalActive > 0 ? 'var(--accent-text)' : 'var(--text-primary)',
                  whiteSpace: 'nowrap',
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                }}
              >
                {totalActive > 0
                  ? totalUpBps > 0
                    ? `↓ ${formatSpeed(totalDownBps)} · ↑ ${formatSpeed(totalUpBps)}`
                    : `↓ ${formatSpeed(totalDownBps)}`
                  : 'FluxGet Mini'}
              </span>
            </div>
            <div style={{ fontSize: '10.5px', color: 'var(--text-muted)', whiteSpace: 'nowrap' }}>
              {totalActive > 0
                ? `${totalActive} 項運作中${btActiveCount > 0 ? ` (含 ${btActiveCount} BT)` : ''}${uploadProgress?.uploading ? ' · 上傳中' : ''}`
                : `待機中 · ${allDownloadTasks.length} 下載 / ${uploadRecords.length} 上傳`}
            </div>
          </div>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: '3px', flexShrink: 0 }}>
          <button
            type="button"
            className="btn btn-primary"
            style={{
              height: '26px',
              padding: isCompactWidth ? '0 7px' : '0 9px',
              borderRadius: btnRadius,
              fontSize: '11.5px',
              gap: '3px',
            }}
            title="快速貼上並加入下載連結"
            onClick={() => void handleToggleAdd()}
          >
            <Plus size={13} />
            {!isCompactWidth && <span>新增</span>}
          </button>

          <button
            type="button"
            className="btn btn-icon"
            style={{ width: '26px', height: '26px', borderRadius: btnRadius, fontSize: '12px' }}
            title={isApple ? '目前為 macOS 風格（點擊切換 Win11 風格）' : '目前為 Win11 風格（點擊切換 macOS 風格）'}
            onClick={() => {
              const next: MiniStyle = isApple ? 'fluent' : 'apple';
              setMiniStyle(next);
              flashHint(next === 'apple' ? '已切換為 macOS 圓潤風格' : '已切換為 Win11 俐落風格');
            }}
          >
            {isApple ? '🍎' : '🪟'}
          </button>

          <button
            type="button"
            className="btn btn-icon"
            style={{ width: '26px', height: '26px', borderRadius: btnRadius }}
            title={miniTheme === 'dark' ? '切換為亮色外觀' : '切換為深色外觀'}
            onClick={() => {
              const next: MiniTheme = miniTheme === 'dark' ? 'light' : 'dark';
              setMiniTheme(next);
              flashHint(next === 'light' ? '已切換為亮色模式' : '已切換為深色模式');
            }}
          >
            {miniTheme === 'dark' ? <Sun size={13} /> : <Moon size={13} />}
          </button>

          <button
            type="button"
            className="btn btn-icon"
            style={{ width: '26px', height: '26px', borderRadius: btnRadius }}
            title="展開完整主視窗"
            onClick={() => void fluxClient.focusMainWindow()}
          >
            <Maximize2 size={12} />
          </button>

          <button
            type="button"
            className="btn btn-icon btn-danger-soft"
            style={{ width: '26px', height: '26px', borderRadius: btnRadius }}
            title="關閉簡易視窗"
            onClick={() => void windowClose()}
          >
            <X size={13} />
          </button>
        </div>
      </div>

      {/* Quick Inline Add Link Bar */}
      {showAdd && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void submitUrl(urlInput);
          }}
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: '6px',
            padding: '7px 10px',
            background: 'var(--bg-surface)',
            borderBottom: '1px solid var(--border-subtle)',
            flexShrink: 0,
          }}
        >
          <input
            ref={inputRef}
            type="text"
            placeholder="貼上載點或 YouTube 網址..."
            value={urlInput}
            onChange={(e) => setUrlInput(e.target.value)}
            className="input-control mono"
            style={{ height: '28px', fontSize: '11.5px', padding: '0 8px', flex: 1, minWidth: 0 }}
          />
          <button
            type="submit"
            className="btn btn-primary"
            disabled={adding || !urlInput.trim()}
            style={{ height: '28px', padding: '0 10px', fontSize: '11.5px', borderRadius: btnRadius, flexShrink: 0 }}
          >
            <Check size={13} /> 加入
          </button>
        </form>
      )}

      {showAdd && miniDetected && (
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: '6px',
            padding: '4px 10px',
            background: miniDetected.bg,
            borderBottom: '1px solid var(--border-subtle)',
            fontSize: '11px',
            color: miniDetected.color,
            fontWeight: 600,
            flexShrink: 0,
          }}
        >
          <span>{miniDetected.icon} {miniDetected.label}</span>
        </div>
      )}

      {/* Filter Strip (auto-hidden when resized very short) */}
      {!isCompactHeight && (
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'space-between',
            padding: '5px 10px',
            borderBottom: '1px solid var(--border-subtle)',
            fontSize: '11px',
            flexShrink: 0,
          }}
        >
          <div style={{ display: 'flex', alignItems: 'center', gap: '4px' }}>
            {(
              [
                ['all', '全部'],
                ['download', '下載'],
                ['upload', '上傳'],
                ['done', '已完成'],
              ] as const
            ).map(([key, label]) => {
              const active = filter === key;
              return (
                <button
                  key={key}
                  type="button"
                  onClick={() => setFilter(key)}
                  style={{
                    border: 'none',
                    cursor: 'pointer',
                    padding: '2px 8px',
                    borderRadius: btnRadius,
                    fontSize: '11px',
                    fontWeight: active ? 600 : 400,
                    background: active ? 'var(--accent-soft)' : 'transparent',
                    color: active ? 'var(--accent-text)' : 'var(--text-muted)',
                  }}
                >
                  {label}
                </button>
              );
            })}
          </div>
          {completedCount > 0 && (
            <button
              type="button"
              onClick={() => void handleClearCompleted()}
              style={{
                border: 'none',
                background: 'transparent',
                color: 'var(--text-muted)',
                fontSize: '11px',
                cursor: 'pointer',
                padding: '2px 4px',
              }}
              title="清除所有已完成的任務紀錄（不刪除本機檔案）"
            >
              清除已完成
            </button>
          )}
        </div>
      )}

      {/* Scrollable Mini Task List */}
      <div
        style={{
          flex: 1,
          minHeight: 0,
          overflowY: 'auto',
          padding: '8px',
          display: 'flex',
          flexDirection: 'column',
          gap: '6px',
        }}
      >
        {filteredTasks.length === 0 &&
        filteredUploads.length === 0 &&
        !(uploadProgress?.uploading && filter !== 'download' && filter !== 'done') ? (
          <div
            style={{
              flex: 1,
              display: 'flex',
              flexDirection: 'column',
              alignItems: 'center',
              justifyContent: 'center',
              gap: '5px',
              color: 'var(--text-muted)',
              fontSize: '12px',
              textAlign: 'center',
              padding: '12px',
            }}
          >
            <DownloadCloud size={22} style={{ opacity: 0.45 }} />
            <div>
              {allDownloadTasks.length === 0 && uploadRecords.length === 0
                ? '點擊上方「＋新增」加入連結，或直接拖曳網址進來'
                : '此分類目前沒有任務'}
            </div>
          </div>
        ) : (
          <>
            {uploadProgress?.uploading && filter !== 'download' && filter !== 'done' && (
              <div
                style={{
                  padding: '8px 9px',
                  borderRadius: cardRadius,
                  background: 'var(--bg-surface)',
                  border: '1px solid var(--accent-primary)',
                  display: 'flex',
                  flexDirection: 'column',
                  gap: '5px',
                }}
              >
                <div style={{ display: 'flex', alignItems: 'center', gap: '6px', minWidth: 0 }}>
                  <span
                    style={{
                      fontSize: '9.5px',
                      fontWeight: 700,
                      padding: '1px 5px',
                      borderRadius: '4px',
                      background: 'rgba(10, 132, 255, 0.16)',
                      color: '#0a84ff',
                      flexShrink: 0,
                    }}
                  >
                    上傳中
                  </span>
                  <div
                    title={uploadProgress.filename}
                    style={{
                      fontSize: '12px',
                      fontWeight: 600,
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                      flex: 1,
                      minWidth: 0,
                    }}
                  >
                    {uploadProgress.filename || '雲端上傳中...'}
                  </div>
                </div>
                <div className="progress-track" style={{ height: '5px' }}>
                  <div
                    className="progress-fill"
                    style={{ width: `${Math.min(100, Math.max(2, Math.round(uploadProgress.percent)))}%` }}
                  />
                </div>
                <div
                  className="num-tabular"
                  style={{ display: 'flex', justifyContent: 'space-between', fontSize: '10.5px', color: 'var(--text-muted)' }}
                >
                  <span>
                    {formatBytes(uploadProgress.uploadedBytes)} / {formatBytes(uploadProgress.totalBytes)} ·{' '}
                    {uploadProgress.percent.toFixed(1)}%
                  </span>
                  <span style={{ color: 'var(--accent-text)', fontWeight: 600 }}>
                    ↑ {formatSpeed(uploadProgress.speedBps)}
                  </span>
                </div>
              </div>
            )}

            {filteredTasks.map((t) => {
            const isBt = isBtUnifiedId(t.id);
            const isRunning =
              t.status === 'downloading' || t.status === 'probing' || t.status === 'verifying';
            const canResume = t.status === 'paused' || t.status === 'error';
            const isCompleted = t.status === 'completed';
            const ratio = getProgressRatio(t.downloadedBytes, t.totalBytes);
            const badge = isBt
              ? { label: 'BT', bg: 'rgba(48, 209, 88, 0.16)', color: '#30d158' }
              : getFileBadge(t.filename);

            return (
              <div
                key={t.id}
                style={{
                  padding: '8px 9px',
                  borderRadius: cardRadius,
                  background: 'var(--bg-surface)',
                  border: '1px solid var(--border-subtle)',
                  display: 'flex',
                  flexDirection: 'column',
                  gap: '5px',
                }}
              >
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '6px' }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flex: 1, minWidth: 0 }}>
                    <span
                      style={{
                        fontSize: '9.5px',
                        fontWeight: 700,
                        padding: '1px 5px',
                        borderRadius: '4px',
                        background: badge.bg,
                        color: badge.color,
                        flexShrink: 0,
                      }}
                    >
                      {badge.label}
                    </span>
                    <div
                      title={t.filename}
                      style={{
                        fontSize: '12px',
                        fontWeight: 600,
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                        whiteSpace: 'nowrap',
                        flex: 1,
                        minWidth: 0,
                      }}
                    >
                      {t.filename}
                    </div>
                  </div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: '3px', flexShrink: 0 }}>
                    {isRunning && (
                      <button
                        type="button"
                        className="btn btn-icon"
                        style={{ width: '22px', height: '22px', borderRadius: '6px' }}
                        title="暫停"
                        onClick={() => void handlePauseTask(t.id)}
                      >
                        <Pause size={11} />
                      </button>
                    )}
                    {canResume && (
                      <button
                        type="button"
                        className="btn btn-icon btn-primary"
                        style={{ width: '22px', height: '22px', borderRadius: '6px' }}
                        title="繼續下載"
                        onClick={() => void handleResumeTask(t.id)}
                      >
                        <Play size={11} />
                      </button>
                    )}
                    {isCompleted && (
                      <button
                        type="button"
                        className="btn btn-icon"
                        style={{ width: '22px', height: '22px', borderRadius: '6px' }}
                        title="開啟檔案"
                        onClick={() => void fluxClient.openTaskFile(t.id)}
                      >
                        <ExternalLink size={11} />
                      </button>
                    )}
                    <button
                      type="button"
                      className="btn btn-icon btn-danger-soft"
                      style={{ width: '22px', height: '22px', borderRadius: '6px' }}
                      title="移除此任務"
                      onClick={() => void handleDelete(t.id)}
                    >
                      <Trash2 size={11} />
                    </button>
                  </div>
                </div>

                <div className="progress-track" style={{ height: '5px' }}>
                  <div
                    className={`progress-fill ${
                      isCompleted
                        ? 'completed'
                        : t.status === 'paused'
                          ? 'paused'
                          : t.status === 'error'
                            ? 'error'
                            : ''
                    }`}
                    style={{ width: `${Math.round(ratio * 100)}%` }}
                  />
                </div>

                <div
                  className="num-tabular"
                  style={{
                    display: 'flex',
                    justifyContent: 'space-between',
                    fontSize: '10.5px',
                    color: 'var(--text-muted)',
                  }}
                >
                  <span>
                    {formatBytes(t.downloadedBytes)} / {t.totalBytes > 0 ? formatBytes(t.totalBytes) : '--'} ·{' '}
                    {formatPercent(t.downloadedBytes, t.totalBytes)}
                  </span>
                  <span
                    style={{
                      color: isRunning
                        ? 'var(--accent-text)'
                        : isCompleted
                          ? '#30d158'
                          : t.status === 'error'
                            ? '#ff453a'
                            : undefined,
                      fontWeight: isRunning || isCompleted ? 600 : 400,
                    }}
                  >
                    {isRunning
                      ? formatSpeed(t.speedBps)
                      : isCompleted
                        ? '已完成'
                        : t.status === 'paused'
                          ? '已暫停'
                          : t.status === 'error'
                            ? '異常'
                            : '排隊中'}
                  </span>
                </div>
              </div>
            );
          })}

          {filteredUploads.map((rec) => {
            const isDone = rec.status === 'completed';
            const isUploading = rec.status === 'uploading';
            return (
              <div
                key={`up:${rec.id}`}
                style={{
                  padding: '8px 9px',
                  borderRadius: cardRadius,
                  background: 'var(--bg-surface)',
                  border: '1px solid var(--border-subtle)',
                  display: 'flex',
                  flexDirection: 'column',
                  gap: '4px',
                }}
              >
                <div style={{ display: 'flex', alignItems: 'center', gap: '6px', minWidth: 0 }}>
                  <span
                    style={{
                      fontSize: '9.5px',
                      fontWeight: 700,
                      padding: '1px 5px',
                      borderRadius: '4px',
                      background: 'rgba(10, 132, 255, 0.16)',
                      color: '#0a84ff',
                      flexShrink: 0,
                    }}
                  >
                    上傳
                  </span>
                  <div
                    title={rec.filename}
                    style={{
                      fontSize: '12px',
                      fontWeight: 600,
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                      flex: 1,
                      minWidth: 0,
                    }}
                  >
                    {rec.filename}
                  </div>
                  <span
                    style={{
                      fontSize: '10.5px',
                      fontWeight: 600,
                      color: isDone ? '#30d158' : isUploading ? 'var(--accent-text)' : '#ff453a',
                      flexShrink: 0,
                    }}
                  >
                    {isDone ? '已完成' : isUploading ? '上傳中' : '失敗'}
                  </span>
                </div>
                <div
                  className="num-tabular"
                  style={{
                    display: 'flex',
                    justifyContent: 'space-between',
                    fontSize: '10.5px',
                    color: 'var(--text-muted)',
                  }}
                >
                  <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                    {rec.targetLabel} · {rec.remoteDir || '/'}
                  </span>
                  <span style={{ flexShrink: 0 }}>{formatBytes(rec.totalBytes)}</span>
                </div>
              </div>
            );
          })}
          </>
        )}
      </div>

      {/* Footer Status & Resize Hint */}
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          padding: '4px 10px',
          background: 'var(--bg-sidebar)',
          borderTop: '1px solid var(--border-subtle)',
          fontSize: '10.5px',
          color: 'var(--text-muted)',
          flexShrink: 0,
        }}
      >
        <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
          {statusHint ?? '拖曳連結即可下載 · 視窗邊緣可自由縮放'}
        </span>
        <span style={{ opacity: 0.6, fontSize: '10px', flexShrink: 0, marginLeft: '6px' }}>◢</span>
      </div>
    </div>
  );
};
