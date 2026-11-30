import React, { useMemo, useRef, useState } from 'react';
import {
  getCoreRowModel,
  getSortedRowModel,
  useLegacyTable,
  type LegacyColumnDef,
} from '@tanstack/react-table/legacy';
import { flexRender, type SortingState } from '@tanstack/react-table';
import { useVirtualizer } from '@tanstack/react-virtual';
import {
  ArrowDown,
  ArrowUp,
  Cloud,
  ExternalLink,
  FolderOpen,
  GitBranch,
  Globe,
  Pause,
  Play,
  ShieldAlert,
  ShieldCheck,
  Stethoscope,
  Trash2,
  Video,
  Wrench,
} from 'lucide-react';
import type { DownloadTask } from '../../ipc/types';
import { fluxClient, isTauriRuntime } from '../../ipc/client';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { diagnoseTaskError } from '../../utils/errorAdvisor';
import { parseBtUnifiedId } from '../../utils/unifiedTasks';
import {
  formatBytes,
  formatEta,
  formatPercent,
  formatSpeed,
  formatTimestamp,
  statusLabel,
} from '../../utils/format';
import { SegmentMapCanvas } from '../inspector/SegmentMapCanvas';
import { BasicCardListView, renderCategoryIcon } from './BasicCardListView';

interface ProDataTableViewProps {
  tasks: DownloadTask[];
}

export const ProDataTableView: React.FC<ProDataTableViewProps> = ({ tasks }) => {
  const inspectedTaskId = useDownloadStore((s) => s.inspectedTaskId);
  const selectedIds = useDownloadStore((s) => s.selectedIds);
  const selectInspectedTask = useDownloadStore((s) => s.selectInspectedTask);
  const toggleSelectTask = useDownloadStore((s) => s.toggleSelectTask);
  const selectAllFiltered = useDownloadStore((s) => s.selectAllFiltered);
  const pauseTask = useDownloadStore((s) => s.pauseTask);
  const resumeTask = useDownloadStore((s) => s.resumeTask);
  const openDeleteConfirm = useDownloadStore((s) => s.openDeleteConfirm);
  const openContextMenu = useDownloadStore((s) => s.openContextMenu);
  const openRefreshUrlModal = useDownloadStore((s) => s.openRefreshUrlModal);
  const setWebdavOpen = useDownloadStore((s) => s.setWebdavOpen);
  const setSettingsModalOpen = useDownloadStore((s) => s.setSettingsModalOpen);
  const openAiDoctor = useDownloadStore((s) => s.openAiDoctor);

  const [sorting, setSorting] = useState<SortingState>([]);
  const scrollParentRef = useRef<HTMLDivElement | null>(null);
  const inTauri = isTauriRuntime();

  const filteredIds = useMemo(() => tasks.map((t) => t.id), [tasks]);
  const allSelected = tasks.length > 0 && filteredIds.every((id) => selectedIds.includes(id));

  const columns = useMemo<LegacyColumnDef<DownloadTask>[]>(
    () => [
      {
        id: 'select',
        header: () => (
          <input
            type="checkbox"
            aria-label="全選目前列表"
            checked={allSelected}
            onChange={() => selectAllFiltered(filteredIds)}
          />
        ),
        size: 36,
        minSize: 36,
        enableSorting: false,
        enableResizing: false,
        cell: ({ row }) => {
          const t = row.original;
          return (
            <div onClick={(e) => e.stopPropagation()} style={{ display: 'flex', justifyContent: 'center' }}>
              <input
                type="checkbox"
                aria-label={`選取 ${t.filename}`}
                checked={selectedIds.includes(t.id)}
                onChange={() => toggleSelectTask(t.id)}
              />
            </div>
          );
        },
      },
      {
        id: 'filename',
        accessorKey: 'filename',
        header: '檔案名稱',
        size: 240,
        minSize: 150,
        cell: ({ row }) => {
          const t = row.original;
          return (
            <div style={{ display: 'flex', alignItems: 'center', gap: '8px', minWidth: 0 }}>
              <span style={{ color: 'var(--accent-text)', display: 'inline-flex', flexShrink: 0 }}>
                {t.mediaOptions ? <Video size={15} /> : renderCategoryIcon(t.category, 15)}
              </span>
              <span
                style={{
                  fontWeight: 600,
                  overflow: 'hidden',
                  textOverflow: 'ellipsis',
                  whiteSpace: 'nowrap',
                }}
                title={t.filename}
              >
                {t.filename}
              </span>
              {t.antiBanTriggered && (
                <span title={t.antiBanNote ?? '防封鎖保護'}>
                  <ShieldAlert size={13} style={{ color: 'var(--status-warning)', flexShrink: 0 }} />
                </span>
              )}
              {t.proxyOverride && (
                <span title={`代理覆寫：${t.proxyOverride}`}>
                  <Globe size={12} style={{ color: 'var(--text-tertiary)', flexShrink: 0 }} />
                </span>
              )}
              {t.mirrorUrls && t.mirrorUrls.length > 0 && (
                <span title={`多源鏡像 (${t.mirrorUrls.length})`}>
                  <GitBranch size={12} style={{ color: 'var(--accent-text)', flexShrink: 0 }} />
                </span>
              )}
            </div>
          );
        },
      },
      {
        id: 'totalBytes',
        accessorKey: 'totalBytes',
        header: '檔案大小',
        size: 96,
        minSize: 78,
        cell: ({ row }) => (
          <span className="num-tabular">
            {row.original.totalBytes > 0 ? formatBytes(row.original.totalBytes) : '串流'}
          </span>
        ),
      },
      {
        id: 'progress',
        accessorFn: (r) => (r.totalBytes > 0 ? r.downloadedBytes / r.totalBytes : 0),
        header: '進度 %',
        size: 76,
        minSize: 64,
        cell: ({ row }) => (
          <span className="num-tabular" style={{ fontWeight: 600 }}>
            {formatPercent(row.original.downloadedBytes, row.original.totalBytes)}
          </span>
        ),
      },
      {
        id: 'segmentBar',
        header: '即時分段進度條',
        size: 160,
        minSize: 110,
        enableSorting: false,
        cell: ({ row }) => {
          const t = row.original;
          return (
            <SegmentMapCanvas
              totalBytes={t.totalBytes}
              downloadedBytes={t.downloadedBytes}
              status={t.status}
              segments={t.segments}
              variant="mini"
              height={9}
            />
          );
        },
      },
      {
        id: 'speedBps',
        accessorKey: 'speedBps',
        header: '即時速度',
        size: 102,
        minSize: 82,
        cell: ({ row }) => {
          const bps = row.original.speedBps;
          return (
            <span
              className="num-tabular"
              style={{
                color: bps > 0 ? 'var(--accent-text)' : 'var(--text-muted)',
                fontWeight: bps > 0 ? 600 : 400,
              }}
            >
              {bps > 0 ? formatSpeed(bps) : '—'}
            </span>
          );
        },
      },
      {
        id: 'etaSeconds',
        accessorFn: (r) => r.etaSeconds ?? Number.MAX_SAFE_INTEGER,
        header: '剩餘時間',
        size: 92,
        minSize: 74,
        cell: ({ row }) => <span className="num-tabular">{formatEta(row.original.etaSeconds)}</span>,
      },
      {
        id: 'connections',
        accessorFn: (r) => r.activeConnections,
        header: '線程/模式',
        size: 86,
        minSize: 70,
        cell: ({ row }) => {
          const t = row.original;
          return t.mediaOptions ? (
            <span className="badge badge-accent">{t.mediaOptions.extractor || '影音'}</span>
          ) : (
            <span className="mono">
              {t.activeConnections}/{t.effectiveMaxConnections}
            </span>
          );
        },
      },
      {
        id: 'supportsRange',
        accessorKey: 'supportsRange',
        header: '續傳能力',
        size: 78,
        minSize: 66,
        cell: ({ row }) => (
          <span className={`badge ${row.original.supportsRange ? 'badge-accent' : ''}`}>
            {row.original.mediaOptions ? 'yt-dlp' : row.original.supportsRange ? '206 Yes' : '單線'}
          </span>
        ),
      },
      {
        id: 'status',
        accessorKey: 'status',
        header: '狀態',
        size: 132,
        minSize: 106,
        cell: ({ row }) => {
          const t = row.original;
          const st = t.status;
          return (
            <div style={{ display: 'flex', flexDirection: 'column', gap: '3px', alignItems: 'flex-start' }}>
              <span
                className={`badge ${
                  st === 'completed'
                    ? 'badge-success'
                    : st === 'error'
                      ? 'badge-danger'
                      : st === 'paused'
                        ? 'badge-warning'
                        : 'badge-accent'
                }`}
              >
                {statusLabel(st)}
              </span>
              {t.autoUpload && (
                <span
                  className={`badge ${
                    t.autoUploadStatus === 'done'
                      ? 'badge-success'
                      : t.autoUploadStatus === 'failed'
                        ? 'badge-danger'
                        : t.autoUploadStatus === 'uploading'
                          ? 'badge-accent'
                          : 'badge-warning'
                  }`}
                  style={{ fontSize: '10.5px', padding: '1px 5px' }}
                  title={t.autoUploadNote ?? ''}
                >
                  <Cloud size={10} />{' '}
                  {t.autoUploadStatus === 'done'
                    ? '已傳雲端'
                    : t.autoUploadStatus === 'failed'
                      ? '上傳失敗'
                      : t.autoUploadStatus === 'uploading'
                        ? '上傳中'
                        : '待傳雲端'}
                </span>
              )}
              {st === 'completed' && t.defenderScanStatus && t.defenderScanStatus !== 'skipped' && (
                <span
                  className={`badge ${
                    t.defenderScanStatus === 'clean'
                      ? 'badge-success'
                      : t.defenderScanStatus === 'threat'
                        ? 'badge-danger'
                        : t.defenderScanStatus === 'scanning'
                          ? 'badge-accent'
                          : 'badge-warning'
                  }`}
                  style={{ fontSize: '10.5px', padding: '1px 5px' }}
                  title={t.defenderScanNote ?? 'Windows Defender 安全掃描'}
                >
                  {t.defenderScanStatus === 'threat' ? (
                    <ShieldAlert size={10} />
                  ) : (
                    <ShieldCheck size={10} />
                  )}{' '}
                  {t.defenderScanStatus === 'clean'
                    ? '安全'
                    : t.defenderScanStatus === 'threat'
                      ? '威脅！'
                      : t.defenderScanStatus === 'scanning'
                        ? '掃描中'
                        : '掃描異常'}
                </span>
              )}
              {st === 'completed' && t.motwApplied && (
                <span
                  className="badge"
                  style={{ fontSize: '10px', padding: '1px 5px' }}
                  title="已套用 MOTW :Zone.Identifier 標記"
                >
                  MOTW
                </span>
              )}
            </div>
          );
        },
      },
      {
        id: 'domain',
        accessorKey: 'domain',
        header: '來源網域 / 儲存位置',
        size: 150,
        minSize: 110,
        cell: ({ row }) => {
          const t = row.original;
          const tip = [
            `來源：${t.finalUrl}`,
            t.saveDir ? `本機：${t.saveDir}` : '',
            t.autoUploadNote ? `雲端：${t.autoUploadNote}` : '',
          ]
            .filter(Boolean)
            .join('\n');
          return (
            <div style={{ display: 'flex', flexDirection: 'column', gap: '1px', overflow: 'hidden' }} title={tip}>
              <span style={{ color: 'var(--text-secondary)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                {t.domain}
              </span>
              {(t.autoUploadNote || t.saveDir) && (
                <span
                  style={{
                    fontSize: '10.5px',
                    color:
                      t.autoUploadStatus === 'failed'
                        ? 'var(--status-danger)'
                        : t.autoUploadStatus === 'done'
                          ? 'var(--status-success, #34d399)'
                          : 'var(--text-muted)',
                    overflow: 'hidden',
                    textOverflow: 'ellipsis',
                    whiteSpace: 'nowrap',
                  }}
                >
                  {t.autoUploadNote || t.saveDir}
                </span>
              )}
            </div>
          );
        },
      },
      {
        id: 'createdAtMs',
        accessorKey: 'createdAtMs',
        header: '建立時間',
        size: 114,
        minSize: 96,
        cell: ({ row }) => (
          <span className="num-tabular" style={{ color: 'var(--text-muted)' }}>
            {formatTimestamp(row.original.createdAtMs)}
          </span>
        ),
      },
      {
        id: 'actions',
        header: '操作',
        size: 132,
        minSize: 110,
        enableSorting: false,
        cell: ({ row }) => {
          const t = row.original;
          const isRunning =
            t.status === 'downloading' || t.status === 'probing' || t.status === 'verifying';
          const canResume = t.status === 'paused' || t.status === 'error';
          const isCompleted = t.status === 'completed';
          return (
            <div
              style={{ display: 'flex', alignItems: 'center', gap: '3px' }}
              onClick={(e) => e.stopPropagation()}
            >
              {isCompleted && inTauri && (
                <>
                  {parseBtUnifiedId(t.id) === null && (
                    <button
                      type="button"
                      className="btn btn-icon btn-ghost"
                      style={{ width: '24px', height: '24px' }}
                      onClick={() => void fluxClient.openTaskFile(t.id).catch(() => {})}
                      title="開啟檔案"
                    >
                      <ExternalLink size={13} />
                    </button>
                  )}
                  <button
                    type="button"
                    className="btn btn-icon btn-ghost"
                    style={{ width: '24px', height: '24px' }}
                    onClick={() => {
                      const btId = parseBtUnifiedId(t.id);
                      if (btId !== null) void fluxClient.btOpenFolder(btId).catch(() => {});
                      else void fluxClient.revealTaskInFolder(t.id).catch(() => {});
                    }}
                    title="開啟所在資料夾"
                  >
                    <FolderOpen size={13} />
                  </button>
                </>
              )}
              {isRunning ? (
                <button
                  type="button"
                  className="btn btn-icon btn-ghost"
                  style={{ width: '24px', height: '24px' }}
                  onClick={() => void pauseTask(t.id)}
                  title="暫停"
                >
                  <Pause size={13} />
                </button>
              ) : canResume ? (
                <button
                  type="button"
                  className="btn btn-icon btn-ghost"
                  style={{ width: '24px', height: '24px', color: 'var(--accent-text)' }}
                  onClick={() => void resumeTask(t.id)}
                  title="繼續"
                >
                  <Play size={13} />
                </button>
              ) : null}
              {t.status === 'error' && parseBtUnifiedId(t.id) === null && (
                <button
                  type="button"
                  className="btn btn-icon btn-ghost"
                  style={{ width: '24px', height: '24px', color: 'var(--accent-text)' }}
                  title="AI 網路醫生：診斷錯誤原因並一鍵修復"
                  onClick={() => openAiDoctor(t.id)}
                >
                  <Stethoscope size={13} />
                </button>
              )}
              {t.status === 'error' && (() => {
                const advice = diagnoseTaskError(t);
                if (!advice) return null;
                return (
                  <button
                    type="button"
                    className="btn btn-icon btn-ghost"
                    style={{ width: '24px', height: '24px', color: 'var(--status-warning)' }}
                    title={`${advice.actionLabel}：${advice.hint}`}
                    onClick={() => {
                      if (advice.actionType === 'refresh-url') openRefreshUrlModal(t.id);
                      else if (advice.actionType === 'open-webdav') setWebdavOpen(true);
                      else if (advice.actionType === 'open-settings') setSettingsModalOpen(true);
                      else void resumeTask(t.id);
                    }}
                  >
                    <Wrench size={13} />
                  </button>
                );
              })()}
              <button
                type="button"
                className="btn btn-icon btn-ghost"
                style={{ width: '24px', height: '24px', color: 'var(--status-danger)' }}
                onClick={() => openDeleteConfirm([t.id])}
                title="移除任務"
              >
                <Trash2 size={13} />
              </button>
            </div>
          );
        },
      },
    ],
    [
      allSelected,
      filteredIds,
      selectedIds,
      inTauri,
      selectAllFiltered,
      toggleSelectTask,
      pauseTask,
      resumeTask,
      openDeleteConfirm,
      openRefreshUrlModal,
      setWebdavOpen,
      setSettingsModalOpen,
    ],
  );

  const table = useLegacyTable({
    data: tasks,
    columns,
    state: { sorting },
    onSortingChange: setSorting,
    columnResizeMode: 'onChange',
    getCoreRowModel: getCoreRowModel(),
    getSortedRowModel: getSortedRowModel(),
  });

  const rows = table.getRowModel().rows;
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scrollParentRef.current,
    estimateSize: () => 36,
    overscan: 10,
  });

  if (tasks.length === 0) {
    return <BasicCardListView tasks={tasks} />;
  }

  const virtualItems = virtualizer.getVirtualItems();
  const paddingTop = virtualItems.length > 0 ? virtualItems[0].start : 0;
  const paddingBottom =
    virtualItems.length > 0
      ? Math.max(0, virtualizer.getTotalSize() - virtualItems[virtualItems.length - 1].end)
      : 0;

  return (
    <div ref={scrollParentRef} className="pro-table-container">
      <table className="pro-table">
        <thead>
          {table.getHeaderGroups().map((headerGroup) => (
            <tr key={headerGroup.id}>
              {headerGroup.headers.map((header) => {
                const canSort = header.column.getCanSort();
                const sorted = header.column.getIsSorted();
                return (
                  <th
                    key={header.id}
                    style={{ width: header.getSize() }}
                    className={canSort ? 'sortable' : ''}
                    onClick={canSort ? header.column.getToggleSortingHandler() : undefined}
                  >
                    <div style={{ display: 'flex', alignItems: 'center', gap: '4px' }}>
                      {flexRender(header.column.columnDef.header, header.getContext())}
                      {sorted === 'asc' && <ArrowUp size={12} />}
                      {sorted === 'desc' && <ArrowDown size={12} />}
                    </div>
                    {header.column.getCanResize() && (
                      <div
                        onMouseDown={header.getResizeHandler()}
                        onTouchStart={header.getResizeHandler()}
                        onClick={(e) => e.stopPropagation()}
                        className={`col-resizer ${header.column.getIsResizing() ? 'isResizing' : ''}`}
                      />
                    )}
                  </th>
                );
              })}
            </tr>
          ))}
        </thead>
        <tbody>
          {paddingTop > 0 && (
            <tr>
              <td colSpan={columns.length} style={{ height: `${paddingTop}px`, padding: 0, border: 'none' }} />
            </tr>
          )}
          {virtualItems.map((vRow) => {
            const row = rows[vRow.index];
            const t = row.original;
            const isSelected = inspectedTaskId === t.id;
            return (
              <tr
                key={row.id}
                className={isSelected ? 'selected' : ''}
                onClick={() => void selectInspectedTask(t.id, 'drawer')}
                onDoubleClick={() => void selectInspectedTask(t.id, 'floating')}
                onContextMenu={(e) => {
                  e.preventDefault();
                  openContextMenu(t.id, e.clientX, e.clientY);
                }}
              >
                {row.getVisibleCells().map((cell) => (
                  <td key={cell.id} style={{ width: cell.column.getSize() }}>
                    {flexRender(cell.column.columnDef.cell, cell.getContext())}
                  </td>
                ))}
              </tr>
            );
          })}
          {paddingBottom > 0 && (
            <tr>
              <td colSpan={columns.length} style={{ height: `${paddingBottom}px`, padding: 0, border: 'none' }} />
            </tr>
          )}
        </tbody>
      </table>
    </div>
  );
};
