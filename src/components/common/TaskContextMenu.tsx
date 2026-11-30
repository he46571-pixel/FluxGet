import React, { useEffect, useMemo } from 'react';
import {
  Activity,
  Archive,
  Cloud,
  Copy,
  ExternalLink,
  FolderOpen,
  Gauge,
  Link2,
  Magnet,
  Pause,
  Play,
  ShieldAlert,
  ShieldCheck,
  Stethoscope,
  Trash2,
  Zap,
} from 'lucide-react';
import { fluxClient } from '../../ipc/client';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { btSnapshotToDownloadTask, parseBtUnifiedId } from '../../utils/unifiedTasks';

const THREAD_PRESETS = [1, 4, 8, 16, 32, 64] as const;
const SPEED_PRESETS: ReadonlyArray<{ label: string; bps: number }> = [
  { label: '不限', bps: 0 },
  { label: '1M', bps: 1_048_576 },
  { label: '5M', bps: 5 * 1_048_576 },
  { label: '10M', bps: 10 * 1_048_576 },
  { label: '25M', bps: 25 * 1_048_576 },
];

export const TaskContextMenu: React.FC = () => {
  const menu = useDownloadStore((s) => s.contextMenu);
  const tasks = useDownloadStore((s) => s.tasks);
  const btTasks = useDownloadStore((s) => s.btTasks);
  const selectedIds = useDownloadStore((s) => s.selectedIds);
  const closeContextMenu = useDownloadStore((s) => s.closeContextMenu);
  const pauseTask = useDownloadStore((s) => s.pauseTask);
  const resumeTask = useDownloadStore((s) => s.resumeTask);
  const batchPause = useDownloadStore((s) => s.batchPause);
  const batchResume = useDownloadStore((s) => s.batchResume);
  const selectInspectedTask = useDownloadStore((s) => s.selectInspectedTask);
  const openDeleteConfirm = useDownloadStore((s) => s.openDeleteConfirm);
  const openRefreshUrlModal = useDownloadStore((s) => s.openRefreshUrlModal);
  const openBtModal = useDownloadStore((s) => s.openBtModal);
  const showToast = useDownloadStore((s) => s.showToast);
  const setGoogleDriveOpen = useDownloadStore((s) => s.setGoogleDriveOpen);
  const openArchivePreview = useDownloadStore((s) => s.openArchivePreview);
  const scanTaskDefender = useDownloadStore((s) => s.scanTaskDefender);
  const openAiDoctor = useDownloadStore((s) => s.openAiDoctor);

  useEffect(() => {
    if (!menu) return;
    const onGlobalClick = () => closeContextMenu();
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') closeContextMenu();
    };
    window.addEventListener('click', onGlobalClick);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('click', onGlobalClick);
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [menu, closeContextMenu]);

  const task = useMemo(() => {
    if (!menu) return undefined;
    const direct = tasks.find((t) => t.id === menu.taskId);
    if (direct) return direct;
    const btId = parseBtUnifiedId(menu.taskId);
    if (btId !== null) {
      const bt = btTasks.find((b) => b.id === btId);
      if (bt) return btSnapshotToDownloadTask(bt);
    }
    return undefined;
  }, [menu, tasks, btTasks]);

  if (!menu || !task) return null;

  const btId = parseBtUnifiedId(task.id);
  const isBt = btId !== null;
  const isRunning =
    task.status === 'downloading' || task.status === 'probing' || task.status === 'verifying';
  const canResume = task.status === 'paused' || task.status === 'error';
  const isCompleted = task.status === 'completed';
  const isMultiSelected = selectedIds.length > 1 && selectedIds.includes(task.id);

  const left = Math.min(menu.x, window.innerWidth - 280);
  const top = Math.min(menu.y, window.innerHeight - 440);

  const handleSetThreads = async (threads: number) => {
    closeContextMenu();
    try {
      await fluxClient.updateTaskTuning(task.id, {
        maxConnections: threads,
        forceMaxConnections: true,
      });
      showToast(`⚡ 已即時調整「${task.filename}」為 ${threads} 線程`, 'success');
    } catch (err) {
      showToast(`調整線程失敗：${String(err)}`, 'error');
    }
  };

  const handleSetSpeedLimit = async (bps: number, label: string) => {
    closeContextMenu();
    try {
      await fluxClient.updateTaskTuning(task.id, { speedLimitBps: bps });
      showToast(
        bps === 0
          ? `🚀 已解除「${task.filename}」單任務限速`
          : `🚀 已設定「${task.filename}」限速 ${label}/s`,
        'success',
      );
    } catch (err) {
      showToast(`調整限速失敗：${String(err)}`, 'error');
    }
  };

  return (
    <div
      className="context-menu"
      style={{
        left: `${Math.max(8, left)}px`,
        top: `${Math.max(8, top)}px`,
        minWidth: '264px',
        maxWidth: '300px',
      }}
      onClick={(e) => e.stopPropagation()}
    >
      {isRunning ? (
        <button
          type="button"
          className="context-menu-item"
          onClick={() => {
            closeContextMenu();
            void pauseTask(task.id);
          }}
        >
          <Pause size={14} /> 暫停下載
        </button>
      ) : canResume || (isBt && !isRunning) ? (
        <button
          type="button"
          className="context-menu-item"
          onClick={() => {
            closeContextMenu();
            void resumeTask(task.id);
          }}
        >
          <Play size={14} /> {isBt ? '繼續下載 / 做種' : '從斷點繼續下載'}
        </button>
      ) : null}

      {isCompleted && !isBt && (
        <button
          type="button"
          className="context-menu-item"
          onClick={() => {
            closeContextMenu();
            void fluxClient.openTaskFile(task.id).catch(() => {});
          }}
        >
          <ExternalLink size={14} /> 開啟檔案
        </button>
      )}

      <button
        type="button"
        className="context-menu-item"
        onClick={() => {
          closeContextMenu();
          if (btId !== null) {
            void fluxClient.btOpenFolder(btId).catch(() => {});
          } else {
            void fluxClient.revealTaskInFolder(task.id).catch(() => {});
          }
        }}
      >
        <FolderOpen size={14} /> 開啟所在資料夾
      </button>

      {!isBt && !task.mediaOptions && (
        <>
          <div className="context-menu-sep" />
          <div style={{ padding: '5px 10px' }}>
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: '5px',
                fontSize: '11px',
                color: 'var(--text-muted)',
                marginBottom: '5px',
              }}
            >
              <Zap size={12} /> 即時調整線程數（目前 {task.effectiveMaxConnections}）
            </div>
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: '4px' }}>
              {THREAD_PRESETS.map((n) => (
                <button
                  key={n}
                  type="button"
                  className={`btn ${task.effectiveMaxConnections === n ? 'btn-primary' : ''}`}
                  style={{ height: '22px', padding: '0 7px', fontSize: '11px' }}
                  onClick={() => void handleSetThreads(n)}
                >
                  {n}
                </button>
              ))}
            </div>
          </div>

          <div style={{ padding: '4px 10px 6px' }}>
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                gap: '5px',
                fontSize: '11px',
                color: 'var(--text-muted)',
                marginBottom: '5px',
              }}
            >
              <Gauge size={12} /> 單任務限速
            </div>
            <div style={{ display: 'flex', flexWrap: 'wrap', gap: '4px' }}>
              {SPEED_PRESETS.map((p) => (
                <button
                  key={p.label}
                  type="button"
                  className={`btn ${task.speedLimitBps === p.bps ? 'btn-primary' : ''}`}
                  style={{ height: '22px', padding: '0 7px', fontSize: '11px' }}
                  onClick={() => void handleSetSpeedLimit(p.bps, p.label)}
                >
                  {p.label}
                </button>
              ))}
            </div>
          </div>
        </>
      )}

      <div className="context-menu-sep" />

      {isBt ? (
        <button
          type="button"
          className="context-menu-item"
          onClick={() => {
            closeContextMenu();
            openBtModal('');
          }}
        >
          <Magnet size={14} /> 開啟 BT 挑檔與詳細進度視窗
        </button>
      ) : (
        <button
          type="button"
          className="context-menu-item"
          onClick={() => {
            closeContextMenu();
            void selectInspectedTask(task.id, 'floating');
          }}
        >
          <Activity size={14} /> 開啟獨立線程監控器
        </button>
      )}

      {!isBt && task.status === 'error' && (
        <button
          type="button"
          className="context-menu-item"
          onClick={() => {
            closeContextMenu();
            openAiDoctor(task.id);
          }}
        >
          <Stethoscope size={14} /> AI 網路醫生診斷與修復...
        </button>
      )}

      {!isBt && !isCompleted && (
        <button
          type="button"
          className="context-menu-item"
          onClick={() => {
            closeContextMenu();
            openRefreshUrlModal(task.id);
          }}
        >
          <Link2 size={14} /> 更新過期下載連結...
        </button>
      )}

      <button
        type="button"
        className="context-menu-item"
        onClick={() => {
          closeContextMenu();
          void navigator.clipboard?.writeText(task.url).catch(() => {});
          showToast(isBt ? '已複製 BT InfoHash／連結' : '已複製原始下載連結', 'info');
        }}
      >
        <Copy size={14} /> {isBt ? '複製 InfoHash / 連結' : '複製原始下載連結'}
      </button>

      {isCompleted && !isBt && (
        <>
          <button
            type="button"
            className="context-menu-item"
            onClick={() => {
              closeContextMenu();
              showToast(`正在計算「${task.filename}」SHA-256...`, 'info');
              void fluxClient
                .computeTaskHashes(task.id)
                .then((res) => {
                  void navigator.clipboard?.writeText(res.sha256).catch(() => {});
                  showToast(`✅ SHA-256 已複製：${res.sha256.slice(0, 16)}...`, 'success');
                })
                .catch((err) => showToast(`雜湊計算失敗：${String(err)}`, 'error'));
            }}
          >
            <ShieldCheck size={14} /> 計算並複製 SHA-256 校驗碼
          </button>
          <button
            type="button"
            className="context-menu-item"
            onClick={() => {
              closeContextMenu();
              showToast(`正在呼叫 Windows Defender 掃描「${task.filename}」...`, 'info');
              void scanTaskDefender(task.id)
                .then((updated) => {
                  if (updated.defenderScanStatus === 'clean') {
                    showToast(`🛡️ Defender 掃描安全：${task.filename}`, 'success');
                  } else if (updated.defenderScanStatus === 'threat') {
                    showToast(`⚠️ Defender 偵測到威脅：${task.filename}`, 'error');
                  } else {
                    showToast(
                      `Defender 掃描結果：${updated.defenderScanNote || updated.defenderScanStatus || '已完成'}`,
                      'info',
                    );
                  }
                })
                .catch((err) => showToast(`Defender 掃描失敗：${String(err)}`, 'error'));
            }}
          >
            <ShieldAlert size={14} /> Windows Defender 安全掃描
          </button>
          {/\.(zip|tar|tgz|tar\.gz|7z)$/i.test(task.filename) && (
            <button
              type="button"
              className="context-menu-item"
              onClick={() => {
                closeContextMenu();
                openArchivePreview({
                  mode: 'local',
                  taskId: task.id,
                  filename: task.filename,
                });
              }}
            >
              <Archive size={14} /> 預覽壓縮包內容與安全檢查
            </button>
          )}
          <button
            type="button"
            className="context-menu-item"
            onClick={() => {
              closeContextMenu();
              showToast(`正在背景上傳「${task.filename}」至 Google Drive...`, 'info');
              void fluxClient
                .gdriveUploadTask(task.id)
                .then((uploaded) => {
                  showToast(`✅ 已成功備份至 Google Drive：${uploaded.name}`, 'success');
                })
                .catch((err) => {
                  const msg = err instanceof Error ? err.message : String(err);
                  showToast(`❌ Google Drive 上傳失敗：${msg}`, 'error');
                  if (msg.includes('尚未登入')) {
                    setGoogleDriveOpen(true);
                  }
                });
            }}
          >
            <Cloud size={14} /> 備份上傳至 Google Drive
          </button>
        </>
      )}

      {isMultiSelected && (
        <>
          <div className="context-menu-sep" />
          <button
            type="button"
            className="context-menu-item"
            onClick={() => {
              closeContextMenu();
              void batchResume(selectedIds);
            }}
          >
            <Play size={14} /> 批次繼續已選任務 ({selectedIds.length})
          </button>
          <button
            type="button"
            className="context-menu-item"
            onClick={() => {
              closeContextMenu();
              void batchPause(selectedIds);
            }}
          >
            <Pause size={14} /> 批次暫停已選任務 ({selectedIds.length})
          </button>
        </>
      )}

      <div className="context-menu-sep" />

      <button
        type="button"
        className="context-menu-item danger"
        onClick={() => {
          closeContextMenu();
          openDeleteConfirm(isMultiSelected ? selectedIds : [task.id]);
        }}
      >
        <Trash2 size={14} />{' '}
        {isMultiSelected ? `批次移除已選任務 (${selectedIds.length})...` : '移除任務...'}
      </button>
    </div>
  );
};
