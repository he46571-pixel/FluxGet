import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  BarChart3,
  Bot,
  Boxes,
  Cloud,
  Command,
  Eye,
  FolderSync,
  HardDrive,
  Loader2,
  Magnet,
  Pause,
  Play,
  Plus,
  Search,
  Settings,
  Smartphone,
  Sparkles,
  Stethoscope,
  X,
} from 'lucide-react';
import { fluxClient } from '../../ipc/client';
import type { AiCommandAction } from '../../ipc/types';
import { type StatusFilter, useDownloadStore } from '../../stores/useDownloadStore';
import { formatBytes, statusLabel } from '../../utils/format';

interface QuickCommandItem {
  id: string;
  title: string;
  subtitle: string;
  keywords: string;
  icon: React.ReactNode;
  run: () => void;
}

const VALID_STATUS_FILTERS: readonly StatusFilter[] = [
  'all',
  'active',
  'paused',
  'completed',
  'error',
  'uploads',
];

export const CommandPaletteModal: React.FC = () => {
  const open = useDownloadStore((s) => s.commandPaletteOpen);
  const setOpen = useDownloadStore((s) => s.setCommandPaletteOpen);
  const tasks = useDownloadStore((s) => s.tasks);
  const aiProviders = useDownloadStore((s) => s.aiProviders);

  const openAddModal = useDownloadStore((s) => s.openAddModal);
  const openModelHub = useDownloadStore((s) => s.openModelHub);
  const openAiDoctor = useDownloadStore((s) => s.openAiDoctor);
  const setSettingsModalOpen = useDownloadStore((s) => s.setSettingsModalOpen);
  const setCloudExplorerOpen = useDownloadStore((s) => s.setCloudExplorerOpen);
  const setCloudWatchModalOpen = useDownloadStore((s) => s.setCloudWatchModalOpen);
  const setRemoteControlModalOpen = useDownloadStore((s) => s.setRemoteControlModalOpen);
  const setGoogleDriveOpen = useDownloadStore((s) => s.setGoogleDriveOpen);
  const setWebdavOpen = useDownloadStore((s) => s.setWebdavOpen);
  const setStatsModalOpen = useDownloadStore((s) => s.setStatsModalOpen);
  const openBtModal = useDownloadStore((s) => s.openBtModal);
  const selectInspectedTask = useDownloadStore((s) => s.selectInspectedTask);
  const setStatusFilter = useDownloadStore((s) => s.setStatusFilter);
  const setSearchQuery = useDownloadStore((s) => s.setSearchQuery);
  const pauseAll = useDownloadStore((s) => s.pauseAll);
  const resumeAll = useDownloadStore((s) => s.resumeAll);
  const showToast = useDownloadStore((s) => s.showToast);

  const hasActiveAi = aiProviders.some((p) => p.enabled && p.isActive);
  const inputRef = useRef<HTMLInputElement | null>(null);

  const [query, setQuery] = useState('');
  const [parsing, setParsing] = useState(false);
  const [parsedAction, setParsedAction] = useState<AiCommandAction | null>(null);
  const [parseError, setParseError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setQuery('');
    setParsedAction(null);
    setParseError(null);
    const id = window.setTimeout(() => {
      inputRef.current?.focus();
    }, 20);
    return () => window.clearTimeout(id);
  }, [open]);

  const quickCommands = useMemo<QuickCommandItem[]>(
    () => [
      {
        id: 'add-task',
        title: '新增下載任務',
        subtitle: '支援 HTTP/S、cURL / PowerShell 指令貼上、影音與資料夾解析',
        keywords: 'add download url curl new task 新增 下載',
        icon: <Plus size={15} />,
        run: () => {
          setOpen(false);
          openAddModal('', 'direct');
        },
      },
      {
        id: 'model-hub',
        title: '開啟 AI Model Hub & GitHub Releases 下載器',
        subtitle: '解析 HuggingFace GGUF 量化權重與 SHA-256 批次加入佇列',
        keywords: 'model hub huggingface gguf safetensors github release 模型',
        icon: <Boxes size={15} />,
        run: () => {
          setOpen(false);
          openModelHub('');
        },
      },
      {
        id: 'settings',
        title: '開啟系統設定 (Proxy / DoH / HTTP3 / AI 金鑰)',
        subtitle: '設定網域代理分流規則、DNS-over-HTTPS 與 BYOK AI 助理',
        keywords: 'settings proxy doh http3 ai key vault 設定 代理 金鑰',
        icon: <Settings size={15} />,
        run: () => {
          setOpen(false);
          setSettingsModalOpen(true);
        },
      },
      {
        id: 'cloud-watch',
        title: '雲端自動監看資料夾 (Cloud Watch Folder)',
        subtitle: '定期掃描 Google Drive / WebDAV 並自動下載新檔',
        keywords: 'cloud watch folder gdrive webdav sync 監看 自動同步',
        icon: <Eye size={15} />,
        run: () => {
          setOpen(false);
          setCloudWatchModalOpen(true);
        },
      },
      {
        id: 'remote-mcp',
        title: '遠端遙控中心 & 內建 MCP Server (QR / Telegram / MCP)',
        subtitle: '區網手機掃碼遙控、Telegram Bot 白名單與 MCP JSON 設定',
        keywords: 'remote qr telegram bot mcp server 遠端 手機 遙控',
        icon: <Smartphone size={15} />,
        run: () => {
          setOpen(false);
          setRemoteControlModalOpen(true);
        },
      },
      {
        id: 'cloud-explorer',
        title: '統一雲端與儲存空間總管',
        subtitle: 'Google Drive / WebDAV / SMB 跨雲串流傳輸',
        keywords: 'cloud explorer smb rclone sync 雲端 總管',
        icon: <FolderSync size={15} />,
        run: () => {
          setOpen(false);
          setCloudExplorerOpen(true);
        },
      },
      {
        id: 'gdrive',
        title: 'Google Drive 雲端硬碟',
        subtitle: '瀏覽、搜尋與高速下載 Google Drive 檔案',
        keywords: 'google drive gdrive 雲端 硬碟',
        icon: <Cloud size={15} />,
        run: () => {
          setOpen(false);
          setGoogleDriveOpen(true);
        },
      },
      {
        id: 'webdav',
        title: 'WebDAV NAS / OpenList 直連',
        subtitle: '連接 Synology / QNAP / Alist / OpenList',
        keywords: 'webdav nas synology openlist',
        icon: <HardDrive size={15} />,
        run: () => {
          setOpen(false);
          setWebdavOpen(true);
        },
      },
      {
        id: 'bt',
        title: 'BT 種子 / 磁力連結引擎',
        subtitle: '管理 Torrent 任務與檔案選取',
        keywords: 'bt torrent magnet 種子 磁力',
        icon: <Magnet size={15} />,
        run: () => {
          setOpen(false);
          openBtModal('');
        },
      },
      {
        id: 'stats',
        title: '歷史頻寬統計儀表板',
        subtitle: '檢視下載紀錄與匯入/匯出任務清單',
        keywords: 'stats analytics history export 統計 歷史',
        icon: <BarChart3 size={15} />,
        run: () => {
          setOpen(false);
          setStatsModalOpen(true);
        },
      },
      {
        id: 'pause-all',
        title: '全部暫停下載',
        subtitle: '暫停目前所有進行中的下載任務',
        keywords: 'pause all 全部 暫停',
        icon: <Pause size={15} />,
        run: () => {
          setOpen(false);
          void pauseAll();
          showToast('已全部暫停下載', 'info');
        },
      },
      {
        id: 'resume-all',
        title: '全部繼續下載',
        subtitle: '恢復暫停與排隊中的下載任務',
        keywords: 'resume all start 全部 繼續 開始',
        icon: <Play size={15} />,
        run: () => {
          setOpen(false);
          void resumeAll();
          showToast('已全部繼續下載', 'info');
        },
      },
    ],
    [
      openAddModal,
      openBtModal,
      openModelHub,
      pauseAll,
      resumeAll,
      setCloudExplorerOpen,
      setCloudWatchModalOpen,
      setGoogleDriveOpen,
      setOpen,
      setRemoteControlModalOpen,
      setSettingsModalOpen,
      setStatsModalOpen,
      setWebdavOpen,
      showToast,
    ],
  );

  const filteredCommands = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return quickCommands;
    return quickCommands.filter(
      (c) =>
        c.title.toLowerCase().includes(q) ||
        c.subtitle.toLowerCase().includes(q) ||
        c.keywords.toLowerCase().includes(q),
    );
  }, [quickCommands, query]);

  const matchedTasks = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return tasks.slice(0, 5);
    return tasks
      .filter(
        (t) =>
          t.filename.toLowerCase().includes(q) ||
          t.url.toLowerCase().includes(q) ||
          (t.errorMessage ?? '').toLowerCase().includes(q),
      )
      .slice(0, 8);
  }, [tasks, query]);

  if (!open) return null;

  const applyFrontendSideEffect = (res: AiCommandAction) => {
    if (res.action === 'open_modal') {
      const m = (res.modalName ?? '').toLowerCase();
      setOpen(false);
      if (m.includes('model')) openModelHub(res.url ?? '');
      else if (m.includes('setting')) setSettingsModalOpen(true);
      else if (m.includes('gdrive') || m.includes('google')) setGoogleDriveOpen(true);
      else if (m.includes('webdav')) setWebdavOpen(true);
      else if (m.includes('cloud')) setCloudExplorerOpen(true);
      else if (m.includes('bt') || m.includes('torrent')) openBtModal(res.url ?? '');
      else if (m.includes('stat')) setStatsModalOpen(true);
      else openAddModal(res.url ?? '', 'direct');
    } else if (res.action === 'filter_tasks') {
      const normalizedStatus =
        res.filterStatus === 'downloading' ? 'active' : res.filterStatus;
      if (normalizedStatus && VALID_STATUS_FILTERS.includes(normalizedStatus as StatusFilter)) {
        setStatusFilter(normalizedStatus as StatusFilter);
      }
      if (res.searchQuery !== undefined && res.searchQuery !== null) {
        setSearchQuery(res.searchQuery);
      }
      setOpen(false);
    } else if (res.action === 'add_task' && res.url) {
      setOpen(false);
      openAddModal(res.url, 'direct');
    }
  };

  const handleParseCommand = async (execute: boolean) => {
    const q = query.trim();
    if (!q) return;
    setParsing(true);
    setParseError(null);
    try {
      const res = await fluxClient.aiParseCommand(q, execute, hasActiveAi);
      setParsedAction(res);
      if (execute) {
        applyFrontendSideEffect(res);
        showToast(res.summary || '已執行指令', 'success');
        if (res.executed && res.action !== 'open_modal' && res.action !== 'add_task') {
          setOpen(false);
        }
      }
    } catch (err) {
      setParseError(err instanceof Error ? err.message : String(err));
    } finally {
      setParsing(false);
    }
  };

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label="全域智慧指令盤"
      onClick={(e) => {
        if (e.target === e.currentTarget) setOpen(false);
      }}
      onKeyDown={(e) => {
        if (e.key === 'Escape') {
          e.stopPropagation();
          setOpen(false);
        }
      }}
    >
      <div className="modal-card" style={{ maxWidth: '720px' }}>
        <div className="modal-header" style={{ gap: '10px' }}>
          <Command size={16} style={{ color: 'var(--accent)', flexShrink: 0 }} />
          <input
            ref={inputRef}
            type="text"
            className="input-control"
            style={{ flex: 1 }}
            placeholder="搜尋任務、跳轉視窗，或輸入自然語言指令 (例如：把全域限速調成 5MB/s、重試失敗任務)..."
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setParsedAction(null);
              setParseError(null);
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && query.trim()) {
                e.preventDefault();
                if (e.ctrlKey || e.metaKey) {
                  void handleParseCommand(true);
                } else {
                  void handleParseCommand(false);
                }
              }
            }}
          />
          <button
            type="button"
            className="btn-icon"
            onClick={() => setOpen(false)}
            aria-label="關閉指令盤"
          >
            <X size={16} />
          </button>
        </div>

        <div className="modal-body" style={{ maxHeight: '68vh', overflowY: 'auto' }}>
          {/* Natural Language AI Action Bar */}
          {query.trim().length > 0 && (
            <div className="panel-box" style={{ display: 'grid', gap: '8px', fontSize: '12px' }}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
                <span style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
                  <Bot size={14} style={{ color: 'var(--accent)' }} />
                  <strong>自然語言智慧指令</strong>
                  <span className={`badge ${hasActiveAi ? 'badge-accent' : ''}`}>
                    {hasActiveAi ? 'AI + 確定性規則' : '本機規則引擎'}
                  </span>
                </span>
                <div style={{ display: 'flex', gap: '6px' }}>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '26px', fontSize: '11.5px', padding: '0 10px' }}
                    disabled={parsing}
                    onClick={() => void handleParseCommand(false)}
                  >
                    {parsing ? <Loader2 size={12} className="spin" /> : <Sparkles size={12} />}
                    預覽解析 (Enter)
                  </button>
                  <button
                    type="button"
                    className="btn btn-primary"
                    style={{ height: '26px', fontSize: '11.5px', padding: '0 10px' }}
                    disabled={parsing}
                    onClick={() => void handleParseCommand(true)}
                  >
                    解析並執行 (Ctrl+Enter)
                  </button>
                </div>
              </div>

              {parseError && (
                <div style={{ color: 'var(--danger)', fontSize: '11.5px' }}>{parseError}</div>
              )}

              {parsedAction && (
                <div
                  className="alert-banner"
                  style={{
                    display: 'flex',
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    gap: '10px',
                    padding: '8px 10px',
                  }}
                >
                  <div>
                    <div style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
                      <span className="badge badge-accent mono">{parsedAction.action}</span>
                      <strong>{parsedAction.summary}</strong>
                    </div>
                  </div>
                  <button
                    type="button"
                    className="btn btn-primary"
                    style={{ height: '26px', fontSize: '11.5px', flexShrink: 0 }}
                    disabled={parsing}
                    onClick={() => void handleParseCommand(true)}
                  >
                    確認執行
                  </button>
                </div>
              )}
            </div>
          )}

          {/* Quick Actions */}
          {filteredCommands.length > 0 && (
            <div style={{ display: 'grid', gap: '4px' }}>
              <div style={{ fontSize: '11px', fontWeight: 600, color: 'var(--text-tertiary)', padding: '2px 4px' }}>
                快速操作與視窗
              </div>
              {filteredCommands.map((cmd) => (
                <button
                  key={cmd.id}
                  type="button"
                  onClick={cmd.run}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    gap: '10px',
                    padding: '8px 10px',
                    borderRadius: '8px',
                    border: '1px solid var(--border-subtle)',
                    background: 'var(--bg-elevated)',
                    color: 'var(--text-primary)',
                    textAlign: 'left',
                    cursor: 'pointer',
                  }}
                >
                  <span style={{ color: 'var(--accent)', display: 'inline-flex', flexShrink: 0 }}>
                    {cmd.icon}
                  </span>
                  <div style={{ minWidth: 0, flex: 1 }}>
                    <div style={{ fontSize: '12.5px', fontWeight: 600 }}>{cmd.title}</div>
                    <div style={{ fontSize: '11px', color: 'var(--text-tertiary)' }}>{cmd.subtitle}</div>
                  </div>
                </button>
              ))}
            </div>
          )}

          {/* Matching Tasks */}
          {matchedTasks.length > 0 && (
            <div style={{ display: 'grid', gap: '4px' }}>
              <div style={{ fontSize: '11px', fontWeight: 600, color: 'var(--text-tertiary)', padding: '2px 4px', display: 'flex', alignItems: 'center', gap: '4px' }}>
                <Search size={11} /> 任務清單快速檢視
              </div>
              {matchedTasks.map((t) => (
                <div
                  key={t.id}
                  onClick={() => {
                    void selectInspectedTask(t.id, 'drawer');
                    setOpen(false);
                  }}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: '8px',
                    padding: '7px 10px',
                    borderRadius: '8px',
                    border: '1px solid var(--border-subtle)',
                    background: 'var(--bg-elevated)',
                    cursor: 'pointer',
                    fontSize: '12px',
                  }}
                >
                  <div style={{ minWidth: 0, flex: 1 }}>
                    <div style={{ fontWeight: 600, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      {t.filename}
                    </div>
                    <div className="mono" style={{ fontSize: '10.5px', color: 'var(--text-tertiary)', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                      {t.totalBytes ? formatBytes(t.totalBytes) : '未知大小'} · {t.url}
                    </div>
                  </div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexShrink: 0 }}>
                    <span
                      className={`badge ${
                        t.status === 'completed'
                          ? 'badge-success'
                          : t.status === 'error'
                            ? 'badge-danger'
                            : 'badge-accent'
                      }`}
                    >
                      {statusLabel(t.status)}
                    </span>
                    {t.status === 'error' && (
                      <button
                        type="button"
                        className="btn"
                        style={{ height: '24px', padding: '0 8px', fontSize: '11px' }}
                        onClick={(e) => {
                          e.stopPropagation();
                          setOpen(false);
                          openAiDoctor(t.id);
                        }}
                      >
                        <Stethoscope size={11} /> AI 醫生
                      </button>
                    )}
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>

        <div className="modal-footer" style={{ fontSize: '11px', color: 'var(--text-tertiary)', justifyContent: 'space-between' }}>
          <span>快捷鍵：Ctrl+K / Cmd+K 開啟 · Enter 預覽指令 · Ctrl+Enter 直接執行</span>
          <button type="button" className="btn" onClick={() => setOpen(false)}>
            關閉
          </button>
        </div>
      </div>
    </div>
  );
};
