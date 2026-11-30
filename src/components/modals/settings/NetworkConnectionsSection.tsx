import React, { useState } from 'react';
import { FolderOpen, Globe, Loader2, Plus, ShieldCheck, Trash2, Zap } from 'lucide-react';
import { fluxClient } from '../../../ipc/client';
import type { DohProvider, EngineSettings, ProxyRule } from '../../../ipc/types';
import { useDownloadStore } from '../../../stores/useDownloadStore';

interface NetworkConnectionsSectionProps {
  form: EngineSettings;
  setForm: React.Dispatch<React.SetStateAction<EngineSettings | null>>;
  speedMb: number;
  setSpeedMb: (val: number) => void;
  inTauri: boolean;
}

export const NetworkConnectionsSection: React.FC<NetworkConnectionsSectionProps> = ({
  form,
  setForm,
  speedMb,
  setSpeedMb,
  inTauri,
}) => {
  const platform = useDownloadStore((s) => s.platform);
  const [dohTestHost, setDohTestHost] = useState('huggingface.co');
  const [dohTesting, setDohTesting] = useState(false);
  const [dohIps, setDohIps] = useState<string[] | null>(null);
  const [dohError, setDohError] = useState<string | null>(null);

  const [newRuleName, setNewRuleName] = useState('');
  const [newRulePattern, setNewRulePattern] = useState('');
  const [newRuleProxy, setNewRuleProxy] = useState('http://127.0.0.1:7890');
  const [newRuleNote, setNewRuleNote] = useState('');

  const proxyRules = form.proxyRules ?? [];

  const handleTestDoh = async () => {
    const host = dohTestHost.trim() || 'huggingface.co';
    setDohTesting(true);
    setDohError(null);
    setDohIps(null);
    try {
      const ips = await fluxClient.testDoh(
        host,
        form.dohProvider ?? 'cloudflare',
        form.dohCustomUrl?.trim() || undefined,
      );
      setDohIps(ips);
    } catch (err) {
      setDohError(err instanceof Error ? err.message : String(err));
    } finally {
      setDohTesting(false);
    }
  };

  const handleAddProxyRule = () => {
    const pattern = newRulePattern.trim();
    const proxyUrl = newRuleProxy.trim();
    if (!pattern || !proxyUrl) return;
    const rule: ProxyRule = {
      id:
        typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
          ? crypto.randomUUID()
          : `rule-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
      name: newRuleName.trim() || pattern,
      enabled: true,
      domainPattern: pattern,
      proxyUrl,
      note: newRuleNote.trim() || undefined,
    };
    setForm({ ...form, proxyRules: [...proxyRules, rule] });
    setNewRuleName('');
    setNewRulePattern('');
    setNewRuleNote('');
  };

  const handleToggleRule = (id: string) => {
    setForm({
      ...form,
      proxyRules: proxyRules.map((r) => (r.id === id ? { ...r, enabled: !r.enabled } : r)),
    });
  };

  const handleDeleteRule = (id: string) => {
    setForm({
      ...form,
      proxyRules: proxyRules.filter((r) => r.id !== id),
    });
  };

  return (
    <>
      <div className="form-row-2">
        <div className="form-field">
          <label>
            <span>預設單任務線程數 (1 ～ 64)</span>
            <span className="num-tabular">{form.defaultMaxConnections}</span>
          </label>
          <input
            type="range"
            min={1}
            max={64}
            value={form.defaultMaxConnections}
            onChange={(e) =>
              setForm({ ...form, defaultMaxConnections: Number(e.target.value) })
            }
            className="range-slider"
          />
        </div>

        <div className="form-field">
          <label>
            <span>同網域總連線池上限 (HostPool 防封鎖)</span>
            <span className="num-tabular">{form.perHostConnectionCap}</span>
          </label>
          <input
            type="range"
            min={2}
            max={64}
            value={form.perHostConnectionCap}
            onChange={(e) =>
              setForm({ ...form, perHostConnectionCap: Number(e.target.value) })
            }
            className="range-slider"
          />
        </div>
      </div>

      <div className="form-row-2">
        <div className="form-field">
          <label>最大同時下載任務數 (佇列併發)</label>
          <input
            type="number"
            min={1}
            max={16}
            value={form.maxConcurrentTasks}
            onChange={(e) =>
              setForm({
                ...form,
                maxConcurrentTasks: Math.max(1, Math.min(16, Number(e.target.value))),
              })
            }
            className="input-control num-tabular"
          />
        </div>
        <div className="form-field">
          <label>全域總速度上限 (MB/s，0 = 全速不限制)</label>
          <input
            type="number"
            min={0}
            step={0.5}
            value={speedMb}
            onChange={(e) => setSpeedMb(Math.max(0, Number(e.target.value)))}
            className="input-control num-tabular"
          />
        </div>
      </div>

      <div
        style={{
          display: 'grid',
          gap: '8px',
          padding: '11px 12px',
          borderRadius: '8px',
          background: 'var(--bg-sidebar)',
          border: '1px solid var(--border-subtle)',
          fontSize: '12.5px',
        }}
      >
        <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={form.gradualRampUp}
            onChange={(e) => setForm({ ...form, gradualRampUp: e.target.checked })}
          />
          啟用「階梯式平滑升檔 (1 → 4 → 8 → 16 → 32 → 64)」防 WAF 封鎖機制（強烈推薦）
        </label>
        <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={form.smartSizeQuota}
            onChange={(e) => setForm({ ...form, smartSizeQuota: e.target.checked })}
          />
          啟用「依檔案大小自動配額」（小檔免除多餘 TLS 交握，大檔自動拉滿併發）
        </label>
      </div>

      <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '8px' }}>
        <div className="panel-box-header">
          <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer', margin: 0 }}>
            <input
              type="checkbox"
              checked={Boolean(form.watchFolderEnabled)}
              onChange={(e) => setForm({ ...form, watchFolderEnabled: e.target.checked })}
            />
            <span>資料夾監看自動匯入（自動偵測 .torrent 與 .fluxurls.txt）</span>
          </label>
        </div>
        {form.watchFolderEnabled && (
          <div style={{ display: 'flex', gap: '8px' }}>
            <input
              type="text"
              className="input-control mono"
              placeholder="選擇要監看的本機資料夾..."
              value={form.watchFolderDir ?? ''}
              onChange={(e) => setForm({ ...form, watchFolderDir: e.target.value })}
            />
            {inTauri && (
              <button
                type="button"
                className="btn"
                onClick={() => {
                  void fluxClient.pickFolder(form.watchFolderDir || form.defaultSaveDir).then((p) => {
                    if (p) setForm((prev) => (prev ? { ...prev, watchFolderDir: p } : prev));
                  });
                }}
              >
                <FolderOpen size={14} /> 瀏覽...
              </button>
            )}
          </div>
        )}
      </div>

      <div className="form-row-2">
        <div className="form-field">
          <label>下載完成 Webhook 通知網址 (Discord / 通用 JSON)</label>
          <input
            type="text"
            placeholder="https://discord.com/api/webhooks/..."
            value={form.webhookUrl ?? ''}
            onChange={(e) => setForm({ ...form, webhookUrl: e.target.value })}
            className="input-control mono"
          />
        </div>
        <div className="form-field">
          <label>下載完成後執行自訂腳本 (.ps1 / .bat)</label>
          <input
            type="text"
            placeholder="C:\Scripts\post-download.ps1"
            value={form.postDownloadScript ?? ''}
            onChange={(e) => setForm({ ...form, postDownloadScript: e.target.value })}
            className="input-control mono"
          />
        </div>
      </div>

      <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '8px' }}>
        <div className="panel-box-header">
          <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer', margin: 0 }}>
            <input
              type="checkbox"
              checked={Boolean(form.scheduleEnabled)}
              onChange={(e) => setForm({ ...form, scheduleEnabled: e.target.checked })}
            />
            <span>分時段排程器與動態限速（離峰全速／尖峰自動降速）</span>
          </label>
        </div>
        {form.scheduleEnabled && (
          <div style={{ display: 'grid', gap: '8px' }}>
            <div className="form-row-2">
              <div className="form-field">
                <label>離峰開始時間 (0～23 時)</label>
                <input
                  type="number"
                  min={0}
                  max={23}
                  className="input-control num-tabular"
                  value={form.scheduleStartHour ?? 1}
                  onChange={(e) =>
                    setForm({
                      ...form,
                      scheduleStartHour: Math.max(0, Math.min(23, Number(e.target.value))),
                    })
                  }
                />
              </div>
              <div className="form-field">
                <label>離峰結束時間 (0～23 時)</label>
                <input
                  type="number"
                  min={0}
                  max={23}
                  className="input-control num-tabular"
                  value={form.scheduleEndHour ?? 7}
                  onChange={(e) =>
                    setForm({
                      ...form,
                      scheduleEndHour: Math.max(0, Math.min(23, Number(e.target.value))),
                    })
                  }
                />
              </div>
            </div>
            <div className="form-row-2">
              <div className="form-field">
                <label>離峰限速 (MB/s，0 = 全速不限)</label>
                <input
                  type="number"
                  min={0}
                  step={0.5}
                  className="input-control num-tabular"
                  value={Math.round(((form.scheduleOffpeakLimitBps ?? 0) / 1_048_576) * 10) / 10}
                  onChange={(e) =>
                    setForm({
                      ...form,
                      scheduleOffpeakLimitBps: Math.round(
                        Math.max(0, Number(e.target.value)) * 1_048_576,
                      ),
                    })
                  }
                />
              </div>
              <div className="form-field">
                <label>尖峰時段限速 (MB/s，0 = 不限)</label>
                <input
                  type="number"
                  min={0}
                  step={0.5}
                  className="input-control num-tabular"
                  value={
                    Math.round(
                      ((form.schedulePeakLimitBps ?? 5 * 1024 * 1024) / 1_048_576) * 10,
                    ) / 10
                  }
                  onChange={(e) =>
                    setForm({
                      ...form,
                      schedulePeakLimitBps: Math.round(
                        Math.max(0, Number(e.target.value)) * 1_048_576,
                      ),
                    })
                  }
                />
              </div>
            </div>
            <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
              <input
                type="checkbox"
                checked={form.scheduleAutoResume ?? true}
                onChange={(e) =>
                  setForm({ ...form, scheduleAutoResume: e.target.checked })
                }
              />
              進入離峰時段時自動繼續所有暫停中的下載任務
            </label>
          </div>
        )}
      </div>

      {/* v0.7.0 HTTP/3 + DoH */}
      <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '10px' }}>
        <div className="panel-box-header" style={{ flexWrap: 'wrap', gap: '8px' }}>
          <span style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
            <Zap size={14} /> 次世代協定與加密 DNS (HTTP/3 &amp; DoH)
          </span>
          <span
            className={`badge ${platform?.http3Supported ? 'badge-success' : 'badge-warning'}`}
            title="依實際核心建置功能自動偵測"
          >
            {platform?.http3Supported
              ? '核心支援 HTTP/3 (QUIC)'
              : '未啟用 QUIC (自動降級 HTTP/2)'}
          </span>
        </div>

        <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={Boolean(form.preferHttp3)}
            onChange={(e) => setForm({ ...form, preferHttp3: e.target.checked })}
          />
          <span>優先嘗試 HTTP/3 (QUIC) 連線，交握失敗或伺服器不支援時自動無感降級至 HTTP/2</span>
        </label>

        <div
          style={{
            paddingTop: '8px',
            borderTop: '1px solid var(--border-subtle)',
            display: 'grid',
            gap: '8px',
          }}
        >
          <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
            <input
              type="checkbox"
              checked={Boolean(form.dohEnabled)}
              onChange={(e) => setForm({ ...form, dohEnabled: e.target.checked })}
            />
            <span style={{ display: 'flex', alignItems: 'center', gap: '5px' }}>
              <ShieldCheck size={13} /> 啟用 DNS-over-HTTPS (DoH) 防止 DNS 污染並加速邊緣節點解析
            </span>
          </label>

          <div className="form-row-2">
            <div className="form-field">
              <label>DoH 解析服務商</label>
              <select
                className="select-control"
                value={form.dohProvider ?? 'cloudflare'}
                onChange={(e) =>
                  setForm({ ...form, dohProvider: e.target.value as DohProvider })
                }
              >
                <option value="cloudflare">Cloudflare (1.1.1.1 / cloudflare-dns.com)</option>
                <option value="google">Google Public DNS (dns.google)</option>
                <option value="custom">自訂 DoH EndPoint…</option>
              </select>
            </div>
            <div className="form-field">
              <label>
                {(form.dohProvider ?? 'cloudflare') === 'custom'
                  ? '自訂 DoH URL (RFC 8484 JSON)'
                  : 'DoH 測試網域'}
              </label>
              {(form.dohProvider ?? 'cloudflare') === 'custom' ? (
                <input
                  type="text"
                  className="input-control mono"
                  placeholder="https://dns.quad9.net:5053/dns-query"
                  value={form.dohCustomUrl ?? ''}
                  onChange={(e) => setForm({ ...form, dohCustomUrl: e.target.value })}
                />
              ) : (
                <div style={{ display: 'flex', gap: '6px' }}>
                  <input
                    type="text"
                    className="input-control mono"
                    placeholder="huggingface.co"
                    value={dohTestHost}
                    onChange={(e) => setDohTestHost(e.target.value)}
                  />
                  <button
                    type="button"
                    className="btn"
                    style={{ flexShrink: 0 }}
                    disabled={dohTesting}
                    onClick={() => void handleTestDoh()}
                  >
                    {dohTesting ? <Loader2 size={13} className="spin" /> : '測試 DoH'}
                  </button>
                </div>
              )}
            </div>
          </div>

          {(form.dohProvider ?? 'cloudflare') === 'custom' && (
            <div style={{ display: 'flex', gap: '8px', alignItems: 'center' }}>
              <input
                type="text"
                className="input-control mono"
                placeholder="輸入測試網域，例如 huggingface.co"
                value={dohTestHost}
                onChange={(e) => setDohTestHost(e.target.value)}
              />
              <button
                type="button"
                className="btn"
                style={{ flexShrink: 0 }}
                disabled={dohTesting}
                onClick={() => void handleTestDoh()}
              >
                {dohTesting ? <Loader2 size={13} className="spin" /> : '測試 DoH 解析'}
              </button>
            </div>
          )}

          {dohError && (
            <span style={{ fontSize: '11.5px', color: 'var(--danger)' }}>
              DoH 解析失敗：{dohError}
            </span>
          )}
          {dohIps && (
            <div className="alert-banner" style={{ fontSize: '11.5px', padding: '6px 10px' }}>
              解析結果 ({dohTestHost.trim() || 'huggingface.co'})：{' '}
              <span className="mono">{dohIps.length > 0 ? dohIps.join(', ') : '(無回傳 IP)'}</span>
            </div>
          )}
        </div>
      </div>

      {/* v0.7.0 智慧代理路由與分流規則 */}
      <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '10px' }}>
        <div className="panel-box-header" style={{ flexWrap: 'wrap', gap: '8px' }}>
          <span style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
            <Globe size={14} /> 智慧代理與網域分流規則 (Proxy Routing)
          </span>
          <span className="badge badge-accent">{proxyRules.length} 條規則</span>
        </div>

        <div className="form-field">
          <label>全域預設代理 (未命中下列規則時套用；留空則不強制代理，可填 direct / system / http://... / socks5://...)</label>
          <input
            type="text"
            className="input-control mono"
            placeholder="留空 / system / direct / http://127.0.0.1:7890"
            value={form.defaultProxy ?? ''}
            onChange={(e) => setForm({ ...form, defaultProxy: e.target.value })}
          />
        </div>

        {proxyRules.length > 0 && (
          <div style={{ display: 'grid', gap: '6px' }}>
            {proxyRules.map((rule) => (
              <div
                key={rule.id}
                style={{
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: '8px',
                  padding: '6px 10px',
                  borderRadius: '8px',
                  background: 'var(--bg-elevated)',
                  border: '1px solid var(--border-subtle)',
                }}
              >
                <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer', flex: 1, minWidth: 0 }}>
                  <input
                    type="checkbox"
                    checked={rule.enabled}
                    onChange={() => handleToggleRule(rule.id)}
                  />
                  <div style={{ display: 'flex', flexDirection: 'column', minWidth: 0 }}>
                    <span style={{ fontWeight: 600 }}>
                      {rule.name}{' '}
                      <span className="mono" style={{ fontWeight: 400, color: 'var(--text-secondary)' }}>
                        ({rule.domainPattern})
                      </span>
                    </span>
                    <span className="mono" style={{ fontSize: '11px', color: 'var(--text-tertiary)' }}>
                      → {rule.proxyUrl}
                      {rule.note ? ` · ${rule.note}` : ''}
                    </span>
                  </div>
                </label>
                <button
                  type="button"
                  className="btn-icon btn-danger-soft"
                  title="刪除此代理規則"
                  onClick={() => handleDeleteRule(rule.id)}
                >
                  <Trash2 size={13} />
                </button>
              </div>
            ))}
          </div>
        )}

        <div
          style={{
            display: 'grid',
            gap: '6px',
            padding: '8px 10px',
            borderRadius: '8px',
            background: 'var(--bg-sidebar)',
            border: '1px dashed var(--border-subtle)',
          }}
        >
          <div style={{ fontSize: '11.5px', fontWeight: 600, color: 'var(--text-secondary)' }}>
            新增網域分流規則
          </div>
          <div className="form-row-2">
            <input
              type="text"
              className="input-control"
              placeholder="規則名稱 (例：HuggingFace 走本地代理)"
              value={newRuleName}
              onChange={(e) => setNewRuleName(e.target.value)}
            />
            <input
              type="text"
              className="input-control mono"
              placeholder="網域萬用字元 (例：*.huggingface.co)"
              value={newRulePattern}
              onChange={(e) => setNewRulePattern(e.target.value)}
            />
          </div>
          <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap' }}>
            <input
              type="text"
              className="input-control mono"
              style={{ flex: 1, minWidth: '180px' }}
              placeholder="代理 URL 或 direct / system (例：socks5://127.0.0.1:1080)"
              value={newRuleProxy}
              onChange={(e) => setNewRuleProxy(e.target.value)}
            />
            <input
              type="text"
              className="input-control"
              style={{ flex: 1, minWidth: '140px' }}
              placeholder="備註 (選填)"
              value={newRuleNote}
              onChange={(e) => setNewRuleNote(e.target.value)}
            />
            <button
              type="button"
              className="btn btn-primary"
              disabled={!newRulePattern.trim() || !newRuleProxy.trim()}
              onClick={handleAddProxyRule}
            >
              <Plus size={13} /> 新增規則
            </button>
          </div>
        </div>
      </div>
    </>
  );
};
