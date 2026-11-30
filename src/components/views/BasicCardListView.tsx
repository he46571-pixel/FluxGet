import React, { useRef } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import {
  Activity,
  Archive,
  AppWindow,
  Cloud,
  Disc,
  Download,
  ExternalLink,
  File,
  FileText,
  Film,
  FolderOpen,
  GitBranch,
  Globe,
  Music,
  Pause,
  Play,
  Plus,
  ShieldAlert,
  ShieldCheck,
  Stethoscope,
  Trash2,
  Video,
  Wrench,
  Zap,
} from 'lucide-react';
import type { Category, DownloadTask } from '../../ipc/types';
import { fluxClient, getLabStreamUrl, isTauriRuntime } from '../../ipc/client';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { diagnoseTaskError } from '../../utils/errorAdvisor';
import { parseBtUnifiedId } from '../../utils/unifiedTasks';
import {
  categoryLabel,
  formatBytes,
  formatEta,
  formatPercent,
  formatSpeed,
  getProgressRatio,
  statusLabel,
} from '../../utils/format';
import { SegmentMapCanvas } from '../inspector/SegmentMapCanvas';

export function renderCategoryIcon(category: Category, size = 18) {
  switch (category) {
    case 'archive':
      return <Archive size={size} />;
    case 'video':
      return <Film size={size} />;
    case 'audio':
      return <Music size={size} />;
    case 'application':
      return <AppWindow size={size} />;
    case 'diskImage':
      return <Disc size={size} />;
    case 'document':
      return <FileText size={size} />;
    default:
      return <File size={size} />;
  }
}

interface TaskCardItemProps {
  task: DownloadTask;
  isSelected: boolean;
  isChecked: boolean;
  onSelectInspect: (taskId: string, mode: 'drawer' | 'floating') => void;
  onToggleCheck: (taskId: string) => void;
  onPause: (taskId: string) => void;
  onResume: (taskId: string) => void;
  onDelete: (taskId: string) => void;
  onFixError: (task: DownloadTask) => void;
  onPreviewArchive: (task: DownloadTask) => void;
  onContextMenu: (taskId: string, x: number, y: number) => void;
}

const TaskCardItem = React.memo<TaskCardItemProps>(
  ({
    task,
    isSelected,
    isChecked,
    onSelectInspect,
    onToggleCheck,
    onPause,
    onResume,
    onDelete,
    onFixError,
    onPreviewArchive,
    onContextMenu,
  }) => {
    const isRunning =
      task.status === 'downloading' ||
      task.status === 'probing' ||
      task.status === 'verifying';
    const canResume = task.status === 'paused' || task.status === 'error';
    const isCompleted = task.status === 'completed';
    const isArchiveFile = /\.(zip|tar|tgz|tar\.gz|7z)$/i.test(task.filename);
    const ratio = getProgressRatio(task.downloadedBytes, task.totalBytes);
    const inTauri = isTauriRuntime();
    const errorAdvice = diagnoseTaskError(task);

    return (
      <div
        className={`task-card ${isSelected ? 'selected' : ''} ${isChecked ? 'checked' : ''}`}
        onClick={() => onSelectInspect(task.id, 'drawer')}
        onDoubleClick={() => onSelectInspect(task.id, 'floating')}
        onContextMenu={(e) => {
          e.preventDefault();
          onContextMenu(task.id, e.clientX, e.clientY);
        }}
      >
        <div className="task-card-top">
          <div className="task-file-info">
            <input
              type="checkbox"
              aria-label={`選取 ${task.filename}`}
              checked={isChecked}
              onClick={(e) => e.stopPropagation()}
              onChange={() => onToggleCheck(task.id)}
              className="task-checkbox"
            />
            <div className="file-type-icon">{renderCategoryIcon(task.category, 18)}</div>
            <div className="task-title-wrap">
              <div className="task-filename" title={task.filename}>
                {task.filename}
              </div>
              <div className="task-meta-row num-tabular">
                <span>
                  {formatBytes(task.downloadedBytes)} /{' '}
                  {task.totalBytes > 0 ? formatBytes(task.totalBytes) : '串流計算中'} (
                  {formatPercent(task.downloadedBytes, task.totalBytes)})
                </span>
                <span>·</span>
                <span>{categoryLabel(task.category)}</span>
                <span>·</span>
                <span>{task.domain}</span>
                {task.mediaOptions ? (
                  <span className="badge badge-accent">
                    <Video size={11} />{' '}
                    {task.mediaOptions.extractor || '影音解析'}{' '}
                    {task.mediaOptions.audioOnly ? '純音訊' : ''}
                  </span>
                ) : (
                  task.supportsRange && (
                    <span className="badge badge-accent">
                      {isRunning
                        ? `${task.activeConnections}/${task.effectiveMaxConnections} 線程運作中`
                        : `最高 ${task.effectiveMaxConnections} 線程`}
                    </span>
                  )
                )}
                {task.dynamicSplitsCount > 0 && (
                  <span className="badge">動態切分 ×{task.dynamicSplitsCount}</span>
                )}
                {task.proxyOverride && (
                  <span className="badge mono" title={`單任務代理覆寫：${task.proxyOverride}`}>
                    <Globe size={10} /> {task.proxyOverride}
                  </span>
                )}
                {task.mirrorUrls && task.mirrorUrls.length > 0 && (
                  <span
                    className="badge badge-accent"
                    title={`啟用 ${task.mirrorUrls.length} 個備援鏡像節點`}
                  >
                    <GitBranch size={10} /> {task.mirrorUrls.length} 鏡像
                  </span>
                )}
                {task.antiBanTriggered && (
                  <span className="badge badge-warning" title={task.antiBanNote ?? ''}>
                    <ShieldAlert size={11} /> 防封鎖降檔保護
                  </span>
                )}
                {task.saveDir && (
                  <span
                    className="badge"
                    title={`本機儲存路徑：${task.saveDir}`}
                    style={{
                      maxWidth: '210px',
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                    }}
                  >
                    <FolderOpen size={11} /> {task.saveDir}
                  </span>
                )}
                {task.autoUpload && (
                  <span
                    className={`badge ${
                      task.autoUploadStatus === 'done'
                        ? 'badge-success'
                        : task.autoUploadStatus === 'failed'
                          ? 'badge-danger'
                          : task.autoUploadStatus === 'uploading'
                            ? 'badge-accent'
                            : 'badge-warning'
                    }`}
                    title={task.autoUploadNote ?? ''}
                  >
                    <Cloud size={11} />{' '}
                    {task.autoUploadStatus === 'done'
                      ? '雲端已上傳'
                      : task.autoUploadStatus === 'failed'
                        ? '雲端上傳失敗'
                        : task.autoUploadStatus === 'uploading'
                          ? '雲端上傳中...'
                          : '待上傳雲端'}
                  </span>
                )}
                {isCompleted && task.defenderScanStatus && task.defenderScanStatus !== 'skipped' && (
                  <span
                    className={`badge ${
                      task.defenderScanStatus === 'clean'
                        ? 'badge-success'
                        : task.defenderScanStatus === 'threat'
                          ? 'badge-danger'
                          : task.defenderScanStatus === 'scanning'
                            ? 'badge-accent'
                            : 'badge-warning'
                    }`}
                    title={task.defenderScanNote ?? 'Windows Defender 安全掃描結果'}
                  >
                    {task.defenderScanStatus === 'threat' ? (
                      <ShieldAlert size={11} />
                    ) : (
                      <ShieldCheck size={11} />
                    )}{' '}
                    {task.defenderScanStatus === 'clean'
                      ? 'Defender 安全'
                      : task.defenderScanStatus === 'threat'
                        ? '偵測到威脅！'
                        : task.defenderScanStatus === 'scanning'
                          ? 'Defender 掃描中...'
                          : 'Defender 掃描異常'}
                  </span>
                )}
                {isCompleted && task.motwApplied && (
                  <span className="badge" title="已寫入 :Zone.Identifier 網路來源安全標記 (MOTW)">
                    <ShieldCheck size={10} /> MOTW
                  </span>
                )}
              </div>
            </div>
          </div>

          <div
            style={{ display: 'flex', alignItems: 'center', gap: '6px', flexShrink: 0 }}
            onClick={(e) => e.stopPropagation()}
          >
            {isRunning && (
              <div style={{ textAlign: 'right', marginRight: '6px' }} className="num-tabular">
                <div style={{ fontWeight: 700, fontSize: '13.5px', color: 'var(--accent-text)' }}>
                  {formatSpeed(task.speedBps)}
                </div>
                <div style={{ fontSize: '11px', color: 'var(--text-muted)' }}>
                  剩餘 {formatEta(task.etaSeconds)}
                </div>
              </div>
            )}

            {!isRunning && (
              <span
                className={`badge ${
                  isCompleted
                    ? 'badge-success'
                    : task.status === 'error'
                      ? 'badge-danger'
                      : 'badge-warning'
                }`}
              >
                {statusLabel(task.status)}
              </span>
            )}

            {isCompleted && inTauri && (
              <>
                {parseBtUnifiedId(task.id) === null && (
                  <button
                    type="button"
                    className="btn btn-icon"
                    title="開啟檔案"
                    onClick={() => void fluxClient.openTaskFile(task.id).catch(() => {})}
                  >
                    <ExternalLink size={14} />
                  </button>
                )}
                {parseBtUnifiedId(task.id) === null && isArchiveFile && (
                  <button
                    type="button"
                    className="btn btn-icon"
                    title="預覽壓縮包內容與安全檢查"
                    onClick={() => onPreviewArchive(task)}
                  >
                    <Archive size={14} />
                  </button>
                )}
                <button
                  type="button"
                  className="btn btn-icon"
                  title="開啟所在資料夾"
                  onClick={() => {
                    const btId = parseBtUnifiedId(task.id);
                    if (btId !== null) void fluxClient.btOpenFolder(btId).catch(() => {});
                    else void fluxClient.revealTaskInFolder(task.id).catch(() => {});
                  }}
                >
                  <FolderOpen size={14} />
                </button>
              </>
            )}

            {isRunning ? (
              <button
                type="button"
                className="btn btn-icon"
                title="暫停下載"
                onClick={() => onPause(task.id)}
              >
                <Pause size={14} />
              </button>
            ) : canResume ? (
              <button
                type="button"
                className="btn btn-icon btn-primary"
                title="繼續斷點下載"
                onClick={() => onResume(task.id)}
              >
                <Play size={14} />
              </button>
            ) : null}

            <button
              type="button"
              className="btn btn-icon"
              title="開啟進階線程監控器 (雙擊卡片可彈出獨立視窗)"
              onClick={() => onSelectInspect(isSelected ? '' : task.id, 'drawer')}
            >
              <Activity size={14} />
            </button>

            <button
              type="button"
              className="btn btn-icon btn-danger-soft"
              title="移除任務"
              onClick={() => onDelete(task.id)}
            >
              <Trash2 size={14} />
            </button>
          </div>
        </div>

        {task.segments.length > 1 && task.status !== 'completed' ? (
          <SegmentMapCanvas
            totalBytes={task.totalBytes}
            downloadedBytes={task.downloadedBytes}
            status={task.status}
            segments={task.segments}
            variant="mini"
            height={8}
          />
        ) : (
          <div className="progress-track">
            <div
              className={`progress-fill ${
                task.status === 'completed'
                  ? 'completed'
                  : task.status === 'paused'
                    ? 'paused'
                    : task.status === 'error'
                      ? 'error'
                      : ''
              }`}
              style={{ width: `${(task.status === 'completed' ? 1 : ratio) * 100}%` }}
            />
          </div>
        )}

        {task.autoUploadNote && (
          <div
            style={{
              fontSize: '11.5px',
              color:
                task.autoUploadStatus === 'failed'
                  ? 'var(--status-danger)'
                  : task.autoUploadStatus === 'done'
                    ? 'var(--status-success, #34d399)'
                    : 'var(--text-secondary)',
              display: 'flex',
              alignItems: 'center',
              gap: '5px',
            }}
          >
            <Cloud size={12} />
            <span>{task.autoUploadNote}</span>
          </div>
        )}

        {task.errorMessage && (
          <div style={{ display: 'flex', flexDirection: 'column', gap: '4px' }}>
            <div
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: '8px',
                flexWrap: 'wrap',
              }}
              onClick={(e) => e.stopPropagation()}
            >
              <span style={{ fontSize: '11.5px', color: 'var(--status-danger)' }}>
                錯誤原因：{task.errorMessage}
              </span>
              {task.status === 'error' && parseBtUnifiedId(task.id) === null && (
                <button
                  type="button"
                  className="btn btn-primary"
                  style={{ height: '24px', padding: '0 8px', fontSize: '11px', flexShrink: 0 }}
                  onClick={() => useDownloadStore.getState().openAiDoctor(task.id)}
                >
                  <Stethoscope size={11} /> AI 網路醫生
                </button>
              )}
            </div>
            {errorAdvice && (
              <div
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: '8px',
                  flexWrap: 'wrap',
                  fontSize: '11.5px',
                  color: 'var(--text-secondary)',
                }}
                onClick={(e) => e.stopPropagation()}
              >
                <span>💡 修復建議：{errorAdvice.hint}</span>
                <button
                  type="button"
                  className="btn"
                  style={{ height: '24px', padding: '0 8px', fontSize: '11px' }}
                  onClick={() => onFixError(task)}
                >
                  <Wrench size={11} /> {errorAdvice.actionLabel}
                </button>
              </div>
            )}
          </div>
        )}
      </div>
    );
  },
);

interface BasicCardListViewProps {
  tasks: DownloadTask[];
}

export const BasicCardListView: React.FC<BasicCardListViewProps> = ({ tasks }) => {
  const inspectedTaskId = useDownloadStore((s) => s.inspectedTaskId);
  const selectedIds = useDownloadStore((s) => s.selectedIds);
  const selectInspectedTask = useDownloadStore((s) => s.selectInspectedTask);
  const toggleSelectTask = useDownloadStore((s) => s.toggleSelectTask);
  const pauseTask = useDownloadStore((s) => s.pauseTask);
  const resumeTask = useDownloadStore((s) => s.resumeTask);
  const openDeleteConfirm = useDownloadStore((s) => s.openDeleteConfirm);
  const openContextMenu = useDownloadStore((s) => s.openContextMenu);
  const openAddModal = useDownloadStore((s) => s.openAddModal);
  const addTask = useDownloadStore((s) => s.addTask);
  const openRefreshUrlModal = useDownloadStore((s) => s.openRefreshUrlModal);
  const setWebdavOpen = useDownloadStore((s) => s.setWebdavOpen);
  const setSettingsModalOpen = useDownloadStore((s) => s.setSettingsModalOpen);
  const openArchivePreview = useDownloadStore((s) => s.openArchivePreview);

  const handlePreviewArchive = (task: DownloadTask) => {
    openArchivePreview({ mode: 'local', taskId: task.id, filename: task.filename });
  };

  const handleFixError = (task: DownloadTask) => {
    const advice = diagnoseTaskError(task);
    if (!advice) return;
    if (advice.actionType === 'refresh-url') openRefreshUrlModal(task.id);
    else if (advice.actionType === 'open-webdav') setWebdavOpen(true);
    else if (advice.actionType === 'open-settings') setSettingsModalOpen(true);
    else void resumeTask(task.id);
  };

  const virtualParentRef = useRef<HTMLDivElement | null>(null);
  const useVirtual = tasks.length > 25;
  const rowVirtualizer = useVirtualizer({
    count: useVirtual ? tasks.length : 0,
    getScrollElement: () => virtualParentRef.current,
    estimateSize: () => 124,
    overscan: 6,
  });

  if (tasks.length === 0) {
    return (
      <div className="empty-state">
        <div className="brand-logo" style={{ width: '48px', height: '48px', borderRadius: '12px' }}>
          <Zap size={24} />
        </div>
        <h3 style={{ margin: '4px 0 0', fontSize: '15.5px', color: 'var(--text-primary)' }}>
          目前尚無符合條件的下載任務
        </h3>
        <p style={{ margin: 0, maxWidth: '480px', fontSize: '12.8px' }}>
          貼上一般 HTTP/HTTPS 下載連結、YouTube / B站 / TikTok / IG 等影音網址，或透過 Chrome
          擴充功能一鍵接管，享受 1～64 線程高速下載與 NTFS 零合併落盤。
        </p>
        <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap', justifyContent: 'center', marginTop: '6px' }}>
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => openAddModal('', 'direct')}
          >
            <Plus size={15} /> 新增檔案下載
          </button>
          <button
            type="button"
            className="btn"
            onClick={() => openAddModal('', 'media')}
          >
            <Video size={14} /> 下載 YouTube / 平台影音
          </button>
          <button
            type="button"
            className="btn"
            onClick={() =>
              void addTask({
                url: getLabStreamUrl('128mb-turbo'),
                maxConnections: 16,
                forceMaxConnections: true,
                startImmediately: true,
              })
            }
          >
            <Zap size={14} /> 實測 128 MB 多線程壓力檔
          </button>
        </div>

        {!isTauriRuntime() && (
          <div
            style={{
              marginTop: '14px',
              padding: '12px 16px',
              borderRadius: '10px',
              background: 'var(--bg-surface)',
              border: '1px solid var(--accent-primary)',
              display: 'flex',
              alignItems: 'center',
              gap: '10px',
              flexWrap: 'wrap',
              justifyContent: 'center',
            }}
          >
            <span style={{ fontSize: '12.5px', fontWeight: 600, color: 'var(--text-primary)' }}>
              將本軟體與文件下載到您的電腦：
            </span>
            <a
              href="/downloads/FluxGet-Complete-All-In-One.zip"
              download="FluxGet-Complete-All-In-One.zip"
              className="btn btn-primary"
              style={{ textDecoration: 'none' }}
            >
              <Download size={14} /> 下載總打包
            </a>
          </div>
        )}
      </div>
    );
  }

  if (useVirtual) {
    const virtualItems = rowVirtualizer.getVirtualItems();
    return (
      <div
        ref={virtualParentRef}
        className="card-list"
        style={{ height: '100%', overflowY: 'auto', position: 'relative' }}
      >
        <div
          style={{
            height: `${rowVirtualizer.getTotalSize()}px`,
            width: '100%',
            position: 'relative',
          }}
        >
          {virtualItems.map((vRow) => {
            const task = tasks[vRow.index];
            if (!task) return null;
            return (
              <div
                key={task.id}
                data-index={vRow.index}
                ref={rowVirtualizer.measureElement}
                style={{
                  position: 'absolute',
                  top: 0,
                  left: 0,
                  width: '100%',
                  transform: `translateY(${vRow.start}px)`,
                  paddingBottom: '10px',
                }}
              >
                <TaskCardItem
                  task={task}
                  isSelected={inspectedTaskId === task.id}
                  isChecked={selectedIds.includes(task.id)}
                  onSelectInspect={(id, mode) => void selectInspectedTask(id || null, mode)}
                  onToggleCheck={toggleSelectTask}
                  onPause={(id) => void pauseTask(id)}
                  onResume={(id) => void resumeTask(id)}
                  onDelete={(id) => openDeleteConfirm([id])}
                  onFixError={handleFixError}
                  onPreviewArchive={handlePreviewArchive}
                  onContextMenu={openContextMenu}
                />
              </div>
            );
          })}
        </div>
      </div>
    );
  }

  return (
    <div className="card-list">
      {tasks.map((task) => (
        <TaskCardItem
          key={task.id}
          task={task}
          isSelected={inspectedTaskId === task.id}
          isChecked={selectedIds.includes(task.id)}
          onSelectInspect={(id, mode) => void selectInspectedTask(id || null, mode)}
          onToggleCheck={toggleSelectTask}
          onPause={(id) => void pauseTask(id)}
          onResume={(id) => void resumeTask(id)}
          onDelete={(id) => openDeleteConfirm([id])}
          onFixError={handleFixError}
          onPreviewArchive={handlePreviewArchive}
          onContextMenu={openContextMenu}
        />
      ))}
    </div>
  );
};
