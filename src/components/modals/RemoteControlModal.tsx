import React, { useEffect, useMemo, useState } from 'react';
import {
  Bot,
  CheckCircle2,
  Copy,
  Cpu,
  Eye,
  EyeOff,
  Loader2,
  QrCode,
  RefreshCw,
  Send,
  ShieldCheck,
  Smartphone,
  Terminal,
  X,
} from 'lucide-react';
import { fluxClient } from '../../ipc/client';
import type {
  LanRemoteStatus,
  McpClientConfigInfo,
  TelegramBotConfig,
  TelegramBotStatus,
} from '../../ipc/types';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { formatTimestamp } from '../../utils/format';
import { encodeQrMatrix, matrixToSvgPath } from '../../utils/qrCode';

type RemoteTab = 'lan' | 'telegram' | 'mcp';

export const RemoteControlModal: React.FC = () => {
  const open = useDownloadStore((s) => s.remoteControlModalOpen);
  const setOpen = useDownloadStore((s) => s.setRemoteControlModalOpen);
  const showToast = useDownloadStore((s) => s.showToast);

  const [tab, setTab] = useState<RemoteTab>('lan');
  const [error, setError] = useState<string | null>(null);

  // LAN Mobile Web Remote state
  const [lanStatus, setLanStatus] = useState<LanRemoteStatus | null>(null);
  const [lanBusy, setLanBusy] = useState(false);

  // Telegram Bot state
  const [tgConfig, setTgConfig] = useState<TelegramBotConfig>({
    enabled: false,
    botToken: '',
    hasToken: false,
    allowedChatIds: [],
    notifyOnComplete: true,
  });
  const [tgChatIdsText, setTgChatIdsText] = useState('');
  const [tgShowToken, setTgShowToken] = useState(false);
  const [tgStatus, setTgStatus] = useState<TelegramBotStatus | null>(null);
  const [tgBusy, setTgBusy] = useState(false);

  // MCP Server Config state
  const [mcpConfig, setMcpConfig] = useState<McpClientConfigInfo | null>(null);
  const [mcpClientTab, setMcpClientTab] = useState<'claude' | 'cursor' | 'antigravity'>('antigravity');

  useEffect(() => {
    if (!open) return;
    setError(null);
    void fluxClient
      .lanRemoteStatus()
      .then(setLanStatus)
      .catch(() => {});
    void fluxClient
      .telegramGetConfig()
      .then((cfg) => {
        setTgConfig(cfg);
        setTgChatIdsText(cfg.allowedChatIds.join(', '));
      })
      .catch(() => {});
    void fluxClient
      .telegramStatus()
      .then(setTgStatus)
      .catch(() => {});
    void fluxClient
      .mcpGetClientConfig()
      .then(setMcpConfig)
      .catch(() => {});
  }, [open]);

  const qrSvg = useMemo(() => {
    if (!lanStatus?.enabled || !lanStatus.remoteUrl) return null;
    const matrix = encodeQrMatrix(lanStatus.remoteUrl);
    if (!matrix) return null;
    return matrixToSvgPath(matrix, 4);
  }, [lanStatus?.enabled, lanStatus?.remoteUrl]);

  if (!open) return null;

  const copyText = async (text: string, label: string) => {
    try {
      await navigator.clipboard.writeText(text);
      showToast(`已複製${label}`, 'success');
    } catch {
      showToast('剪貼簿寫入失敗，請手動選取複製', 'error');
    }
  };

  const handleToggleLan = async () => {
    setLanBusy(true);
    setError(null);
    try {
      const next = await fluxClient.lanRemoteSetEnabled(!(lanStatus?.enabled ?? false));
      setLanStatus(next);
      showToast(next.enabled ? '區網行動遙控已啟動' : '區網行動遙控已關閉', 'info');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLanBusy(false);
    }
  };

  const handleRotateLanToken = async () => {
    setLanBusy(true);
    setError(null);
    try {
      const next = await fluxClient.lanRemoteRotateToken();
      setLanStatus(next);
      showToast('已輪替配對 Token，舊 QR 碼立即失效', 'success');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setLanBusy(false);
    }
  };

  const parseChatIds = (raw: string): number[] =>
    raw
      .split(/[\s,，]+/)
      .map((s) => s.trim())
      .filter(Boolean)
      .map((s) => Number(s))
      .filter((n) => Number.isSafeInteger(n) && n !== 0);

  const handleSaveTelegram = async () => {
    setTgBusy(true);
    setError(null);
    try {
      const saved = await fluxClient.telegramSaveConfig({
        ...tgConfig,
        allowedChatIds: parseChatIds(tgChatIdsText),
      });
      setTgConfig(saved);
      setTgChatIdsText(saved.allowedChatIds.join(', '));
      const st = await fluxClient.telegramStatus().catch(() => null);
      if (st) setTgStatus(st);
      showToast('Telegram Bot 設定已安全儲存', 'success');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setTgBusy(false);
    }
  };

  const handleTestTelegram = async () => {
    setTgBusy(true);
    setError(null);
    try {
      const ids = parseChatIds(tgChatIdsText);
      const st = await fluxClient.telegramTestBot(
        tgConfig.botToken.trim() || undefined,
        ids[0],
      );
      setTgStatus(st);
      showToast(
        st.botUsername ? `Telegram Bot 連線成功 (@${st.botUsername})` : 'Telegram Bot 連線測試完成',
        'success',
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setTgBusy(false);
    }
  };

  const activeMcpJson =
    mcpConfig === null
      ? ''
      : mcpClientTab === 'claude'
        ? mcpConfig.claudeDesktopJson
        : mcpClientTab === 'cursor'
          ? mcpConfig.cursorJson
          : mcpConfig.antigravityJson;

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label="遠端遙控與 AI MCP 生態整合"
      onClick={(e) => {
        if (e.target === e.currentTarget) setOpen(false);
      }}
    >
      <div className="modal-card" style={{ maxWidth: '780px' }}>
        <div className="modal-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <Smartphone size={17} style={{ color: 'var(--accent)' }} />
            <span>遠端遙控中心 &amp; 內建 MCP Server (#16 · #17)</span>
          </div>
          <button type="button" className="btn-icon" onClick={() => setOpen(false)} aria-label="關閉">
            <X size={16} />
          </button>
        </div>

        <div
          style={{
            padding: '8px 18px',
            borderBottom: '1px solid var(--border-subtle)',
            background: 'var(--bg-sidebar)',
            display: 'flex',
            gap: '6px',
            flexWrap: 'wrap',
          }}
        >
          <button
            type="button"
            className={`btn ${tab === 'lan' ? 'btn-primary' : ''}`}
            style={{ height: '28px', fontSize: '12px' }}
            onClick={() => setTab('lan')}
          >
            <QrCode size={13} /> 區網手機 QR 遙控
          </button>
          <button
            type="button"
            className={`btn ${tab === 'telegram' ? 'btn-primary' : ''}`}
            style={{ height: '28px', fontSize: '12px' }}
            onClick={() => setTab('telegram')}
          >
            <Bot size={13} /> Telegram Bot 機器人
          </button>
          <button
            type="button"
            className={`btn ${tab === 'mcp' ? 'btn-primary' : ''}`}
            style={{ height: '28px', fontSize: '12px' }}
            onClick={() => setTab('mcp')}
          >
            <Terminal size={13} /> 內建 MCP Server
          </button>
        </div>

        <div className="modal-body" style={{ fontSize: '12px' }}>
          {error && (
            <div className="alert-banner" style={{ borderColor: 'var(--danger)', color: 'var(--danger)' }}>
              {error}
            </div>
          )}

          {tab === 'lan' && (
            <div style={{ display: 'grid', gap: '12px' }}>
              <div className="alert-banner" style={{ fontSize: '11.5px', display: 'flex', gap: '8px', alignItems: 'flex-start' }}>
                <ShieldCheck size={15} style={{ flexShrink: 0, color: 'var(--accent)' }} />
                <div>
                  <strong>隔離式安全遙控通道：</strong>桌面擴充橋接維持僅監聽 <span className="mono">127.0.0.1</span>；
                  區網遙控使用獨立可選 TCP 埠與 <span className="mono">SystemRandom</span> 256-bit 一次性配對 Token（常數時間比對 + 24 小時效期）。
                </div>
              </div>

              <div className="panel-box" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '12px', flexWrap: 'wrap' }}>
                <div>
                  <div style={{ fontWeight: 700, fontSize: '13px', display: 'flex', alignItems: 'center', gap: '8px' }}>
                    <span>LAN 手機瀏覽器遙控服務</span>
                    <span className={`badge ${lanStatus?.enabled ? 'badge-success' : ''}`}>
                      {lanStatus?.enabled ? `運行中 :${lanStatus.port}` : '已停用'}
                    </span>
                  </div>
                  <div style={{ color: 'var(--text-secondary)', marginTop: '3px' }}>
                    手機連上相同 Wi-Fi 掃描 QR Code 即可查看進度、新增網址、暫停或恢復下載任務。
                  </div>
                </div>
                <div style={{ display: 'flex', gap: '8px' }}>
                  {lanStatus?.enabled && (
                    <button
                      type="button"
                      className="btn"
                      disabled={lanBusy}
                      onClick={() => void handleRotateLanToken()}
                    >
                      <RefreshCw size={13} /> 輪替金鑰
                    </button>
                  )}
                  <button
                    type="button"
                    className={`btn ${lanStatus?.enabled ? 'btn-danger-soft' : 'btn-primary'}`}
                    disabled={lanBusy}
                    onClick={() => void handleToggleLan()}
                  >
                    {lanBusy ? <Loader2 size={13} className="spin" /> : null}
                    {lanStatus?.enabled ? '關閉區網遙控' : '啟動區網遙控'}
                  </button>
                </div>
              </div>

              {lanStatus?.enabled && (
                <div
                  className="panel-box"
                  style={{
                    display: 'flex',
                    gap: '18px',
                    alignItems: 'center',
                    flexWrap: 'wrap',
                  }}
                >
                  <div
                    style={{
                      padding: '10px',
                      borderRadius: '10px',
                      background: '#ffffff',
                      border: '1px solid var(--border-subtle)',
                      flexShrink: 0,
                    }}
                  >
                    {qrSvg ? (
                      <svg
                        width={168}
                        height={168}
                        viewBox={`0 0 ${qrSvg.viewBoxSize} ${qrSvg.viewBoxSize}`}
                        role="img"
                        aria-label="LAN Remote QR Code"
                        style={{ display: 'block' }}
                      >
                        <rect width={qrSvg.viewBoxSize} height={qrSvg.viewBoxSize} fill="#ffffff" />
                        <path d={qrSvg.pathD} fill="#0f172a" />
                      </svg>
                    ) : (
                      <div style={{ width: 168, height: 168, display: 'flex', alignItems: 'center', justifyContent: 'center', color: '#334155' }}>
                        無法產生 QR 碼
                      </div>
                    )}
                  </div>

                  <div style={{ flex: 1, minWidth: '240px', display: 'grid', gap: '8px' }}>
                    <div className="form-field">
                      <label>手機配對遙控網址</label>
                      <div style={{ display: 'flex', gap: '6px' }}>
                        <input
                          type="text"
                          readOnly
                          className="input-control mono"
                          value={lanStatus.remoteUrl}
                        />
                        <button
                          type="button"
                          className="btn"
                          onClick={() => void copyText(lanStatus.remoteUrl, '遙控網址')}
                        >
                          <Copy size={13} /> 複製
                        </button>
                      </div>
                    </div>
                    <div style={{ display: 'flex', gap: '12px', flexWrap: 'wrap', color: 'var(--text-secondary)', fontSize: '11.5px' }}>
                      <span>區網 IP：<strong className="mono">{lanStatus.lanIp}</strong></span>
                      <span>連接埠：<strong className="mono">{lanStatus.port}</strong></span>
                      <span>已認證裝置：<strong className="num-tabular">{lanStatus.activeSessions}</strong></span>
                      {lanStatus.tokenExpiresAtMs > 0 && (
                        <span>金鑰效期至：{formatTimestamp(lanStatus.tokenExpiresAtMs)}</span>
                      )}
                    </div>
                  </div>
                </div>
              )}
            </div>
          )}

          {tab === 'telegram' && (
            <div style={{ display: 'grid', gap: '10px' }}>
              <div className="alert-banner" style={{ fontSize: '11.5px', display: 'flex', gap: '8px', alignItems: 'flex-start' }}>
                <ShieldCheck size={15} style={{ flexShrink: 0, color: 'var(--accent)' }} />
                <div>
                  <strong>白名單強制驗證：</strong>Bot Token 以 DPAPI 加密儲存。必須至少填寫一組授權的{' '}
                  <span className="mono">allowed_chat_ids</span>；空白或未列於白名單的聊天室將一律被拒絕，不會執行任何{' '}
                  <span className="mono">/list /add /pause /resume /status</span> 指令。
                </div>
              </div>

              {tgStatus && (
                <div className="panel-box" style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: '8px' }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
                    <span className={`badge ${tgStatus.running ? 'badge-success' : ''}`}>
                      {tgStatus.running ? '輪詢運行中' : '未啟動'}
                    </span>
                    {tgStatus.botUsername && (
                      <span className="badge badge-accent mono">@{tgStatus.botUsername}</span>
                    )}
                    <span className="num-tabular" style={{ color: 'var(--text-secondary)' }}>
                      已處理指令：{tgStatus.handledCommands} · 已攔截未授權：{tgStatus.rejectedUnauthorized}
                    </span>
                  </div>
                  {tgStatus.lastError && (
                    <span style={{ color: 'var(--danger)', fontSize: '11.5px' }}>{tgStatus.lastError}</span>
                  )}
                </div>
              )}

              <div className="panel-box" style={{ display: 'grid', gap: '10px' }}>
                <div style={{ display: 'flex', gap: '16px', flexWrap: 'wrap' }}>
                  <label style={{ display: 'flex', alignItems: 'center', gap: '6px', cursor: 'pointer' }}>
                    <input
                      type="checkbox"
                      checked={tgConfig.enabled}
                      onChange={(e) => setTgConfig({ ...tgConfig, enabled: e.target.checked })}
                    />
                    啟用 Telegram Bot 長輪詢遠端控制
                  </label>
                  <label style={{ display: 'flex', alignItems: 'center', gap: '6px', cursor: 'pointer' }}>
                    <input
                      type="checkbox"
                      checked={tgConfig.notifyOnComplete}
                      onChange={(e) =>
                        setTgConfig({ ...tgConfig, notifyOnComplete: e.target.checked })
                      }
                    />
                    下載完成時主動推播通知到授權 Chat ID
                  </label>
                </div>

                <div className="form-field">
                  <label>
                    Telegram Bot Token (@BotFather 取得){' '}
                    {tgConfig.hasToken && !tgConfig.botToken ? '（已加密保存，留空則沿用現有 Token）' : ''}
                  </label>
                  <div style={{ display: 'flex', gap: '6px' }}>
                    <input
                      type={tgShowToken ? 'text' : 'password'}
                      className="input-control mono"
                      placeholder={
                        tgConfig.hasToken
                          ? '已設定（留空維持現有 Token，或輸入新 Token 覆蓋）'
                          : '123456789:AAH...'
                      }
                      value={tgConfig.botToken}
                      onChange={(e) => setTgConfig({ ...tgConfig, botToken: e.target.value })}
                    />
                    <button
                      type="button"
                      className="btn-icon"
                      onClick={() => setTgShowToken((v) => !v)}
                      title={tgShowToken ? '隱藏 Token' : '顯示 Token'}
                    >
                      {tgShowToken ? <EyeOff size={14} /> : <Eye size={14} />}
                    </button>
                  </div>
                </div>

                <div className="form-field">
                  <label>授權 Chat ID 白名單 (逗號分隔數字 ID，可透過 @userinfobot 查詢)</label>
                  <input
                    type="text"
                    className="input-control mono"
                    placeholder="例如：123456789, -100987654321"
                    value={tgChatIdsText}
                    onChange={(e) => setTgChatIdsText(e.target.value)}
                  />
                </div>

                <div style={{ display: 'flex', justifyContent: 'flex-end', gap: '8px' }}>
                  <button
                    type="button"
                    className="btn"
                    disabled={tgBusy}
                    onClick={() => void handleTestTelegram()}
                  >
                    {tgBusy ? <Loader2 size={13} className="spin" /> : <Send size={13} />}
                    測試連線與推播
                  </button>
                  <button
                    type="button"
                    className="btn btn-primary"
                    disabled={tgBusy}
                    onClick={() => void handleSaveTelegram()}
                  >
                    {tgBusy ? <Loader2 size={13} className="spin" /> : <CheckCircle2 size={13} />}
                    儲存 Bot 設定
                  </button>
                </div>
              </div>
            </div>
          )}

          {tab === 'mcp' && (
            <div style={{ display: 'grid', gap: '10px' }}>
              <div className="alert-banner" style={{ fontSize: '11.5px', display: 'flex', gap: '8px', alignItems: 'flex-start' }}>
                <Cpu size={15} style={{ flexShrink: 0, color: 'var(--accent)' }} />
                <div>
                  <strong>Model Context Protocol (MCP) 原生 AI Agent 工具端點：</strong>
                  透過 <span className="mono">fluxget-daemon --mcp</span> 以標準 stdio JSON-RPC 2.0 連接桌面端{' '}
                  <span className="mono">{mcpConfig?.bridgeUrl ?? 'http://127.0.0.1:17890'}</span>，讓 Antigravity / Claude Desktop / Cursor 直接驅動下載任務與 Model Hub。
                </div>
              </div>

              {mcpConfig && (
                <>
                  <div className="panel-box" style={{ display: 'grid', gap: '6px' }}>
                    <div className="panel-box-header">
                      <span>已暴露之 MCP Tools ({mcpConfig.tools.length})</span>
                      <span className="mono" style={{ fontSize: '11px', color: 'var(--text-tertiary)' }}>
                        {mcpConfig.command} {mcpConfig.args.join(' ')}
                      </span>
                    </div>
                    <div style={{ display: 'flex', gap: '6px', flexWrap: 'wrap' }}>
                      {mcpConfig.tools.map((tool) => (
                        <span key={tool} className="badge badge-accent mono">
                          {tool}
                        </span>
                      ))}
                    </div>
                  </div>

                  <div className="panel-box" style={{ display: 'grid', gap: '8px' }}>
                    <div className="panel-box-header" style={{ flexWrap: 'wrap', gap: '8px' }}>
                      <div style={{ display: 'flex', gap: '6px' }}>
                        {(
                          [
                            { id: 'antigravity', label: 'Antigravity' },
                            { id: 'claude', label: 'Claude Desktop' },
                            { id: 'cursor', label: 'Cursor' },
                          ] as const
                        ).map((c) => (
                          <button
                            key={c.id}
                            type="button"
                            className={`btn ${mcpClientTab === c.id ? 'btn-primary' : ''}`}
                            style={{ height: '24px', padding: '0 9px', fontSize: '11px' }}
                            onClick={() => setMcpClientTab(c.id)}
                          >
                            {c.label}
                          </button>
                        ))}
                      </div>
                      <button
                        type="button"
                        className="btn btn-primary"
                        style={{ height: '24px', padding: '0 9px', fontSize: '11px' }}
                        onClick={() => void copyText(activeMcpJson, 'MCP JSON 設定')}
                      >
                        <Copy size={12} /> 一鍵複製設定 JSON
                      </button>
                    </div>
                    <pre
                      className="mono"
                      style={{
                        margin: 0,
                        padding: '10px',
                        borderRadius: '8px',
                        background: 'var(--bg-sidebar)',
                        border: '1px solid var(--border-subtle)',
                        fontSize: '11.5px',
                        overflowX: 'auto',
                        whiteSpace: 'pre',
                      }}
                    >
                      {activeMcpJson}
                    </pre>
                  </div>
                </>
              )}
            </div>
          )}
        </div>

        <div className="modal-footer">
          <button type="button" className="btn" onClick={() => setOpen(false)}>
            關閉
          </button>
        </div>
      </div>
    </div>
  );
};
