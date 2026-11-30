import React, { useEffect, useState } from 'react';
import {
  Bot,
  CheckCircle2,
  Eye,
  EyeOff,
  KeyRound,
  Loader2,
  Plus,
  ShieldCheck,
  Sparkles,
  Trash2,
} from 'lucide-react';
import { fluxClient } from '../../../ipc/client';
import type {
  AiConnectionTestResult,
  AiProviderConfig,
  AiProviderKind,
} from '../../../ipc/types';
import { useDownloadStore } from '../../../stores/useDownloadStore';

interface AiSettingsSectionProps {
  inTauri: boolean;
}

const PROVIDER_PRESETS: Record<
  AiProviderKind,
  { label: string; baseUrl: string; model: string; requiresKey: boolean }
> = {
  openai: {
    label: 'OpenAI (官方 / 相容 API)',
    baseUrl: 'https://api.openai.com/v1',
    model: 'gpt-4o-mini',
    requiresKey: true,
  },
  gemini: {
    label: 'Google Gemini (OpenAI 相容端點)',
    baseUrl: 'https://generativelanguage.googleapis.com/v1beta/openai',
    model: 'gemini-2.5-flash',
    requiresKey: true,
  },
  claude: {
    label: 'Anthropic Claude',
    baseUrl: 'https://api.anthropic.com/v1',
    model: 'claude-3-5-sonnet-latest',
    requiresKey: true,
  },
  ollama: {
    label: 'Ollama 本機模型 (免金鑰、完全離線)',
    baseUrl: 'http://127.0.0.1:11434/v1',
    model: 'qwen2.5:7b',
    requiresKey: false,
  },
  custom: {
    label: '自訂 OpenAI-Compatible 端點',
    baseUrl: '',
    model: '',
    requiresKey: true,
  },
};

function createEmptyProvider(): AiProviderConfig {
  return {
    id:
      typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
        ? crypto.randomUUID()
        : `ai-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
    name: 'OpenAI 預設',
    provider: 'openai',
    baseUrl: PROVIDER_PRESETS.openai.baseUrl,
    apiKey: '',
    model: PROVIDER_PRESETS.openai.model,
    enabled: true,
    isActive: true,
    redactSecrets: true,
    updatedAtMs: Date.now(),
  };
}

export const AiSettingsSection: React.FC<AiSettingsSectionProps> = ({ inTauri }) => {
  const aiProviders = useDownloadStore((s) => s.aiProviders);
  const refreshAiProviders = useDownloadStore((s) => s.refreshAiProviders);
  const saveAiProvider = useDownloadStore((s) => s.saveAiProvider);
  const deleteAiProvider = useDownloadStore((s) => s.deleteAiProvider);

  const [editing, setEditing] = useState<AiProviderConfig>(() => createEmptyProvider());
  const [showKey, setShowKey] = useState(false);
  const [saving, setSaving] = useState(false);
  const [testingId, setTestingId] = useState<string | null>(null);
  const [testResult, setTestResult] = useState<AiConnectionTestResult | null>(null);
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  useEffect(() => {
    void refreshAiProviders();
  }, [refreshAiProviders]);

  const handleProviderKindChange = (kind: AiProviderKind) => {
    const preset = PROVIDER_PRESETS[kind];
    setEditing((prev) => ({
      ...prev,
      provider: kind,
      baseUrl: preset.baseUrl || prev.baseUrl,
      model: preset.model || prev.model,
      name:
        prev.name === '' || Object.values(PROVIDER_PRESETS).some((p) => prev.name.startsWith(p.label.split(' ')[0]))
          ? preset.label.split(' (')[0]
          : prev.name,
    }));
    setTestResult(null);
  };

  const handleSave = async () => {
    if (!editing.name.trim() || !editing.baseUrl.trim() || !editing.model.trim()) {
      setStatusMsg('請填寫名稱、API Base URL 與模型名稱');
      return;
    }
    setSaving(true);
    setStatusMsg(null);
    try {
      await saveAiProvider({
        ...editing,
        name: editing.name.trim(),
        baseUrl: editing.baseUrl.trim(),
        model: editing.model.trim(),
        apiKey: editing.apiKey.trim(),
        updatedAtMs: Date.now(),
      });
      setStatusMsg('AI 設定檔已加密儲存至本機保險庫');
      setEditing(createEmptyProvider());
    } catch (err) {
      setStatusMsg(`儲存失敗：${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setSaving(false);
    }
  };

  const handleTest = async (cfg: AiProviderConfig) => {
    setTestingId(cfg.id);
    setTestResult(null);
    setStatusMsg(null);
    try {
      const res = await fluxClient.aiTestProvider(cfg);
      setTestResult(res);
    } catch (err) {
      setTestResult({
        ok: false,
        latencyMs: 0,
        message: err instanceof Error ? err.message : String(err),
      });
    } finally {
      setTestingId(null);
    }
  };

  const handleSetActive = async (cfg: AiProviderConfig) => {
    setSaving(true);
    try {
      await saveAiProvider({ ...cfg, isActive: true, enabled: true, updatedAtMs: Date.now() });
      setStatusMsg(`已切換使用中 AI 模型為：${cfg.name}`);
    } catch (err) {
      setStatusMsg(`切換失敗：${err instanceof Error ? err.message : String(err)}`);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '12px' }}>
      <div className="panel-box-header" style={{ flexWrap: 'wrap', gap: '8px' }}>
        <span style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
          <Bot size={15} /> AI 網路醫生與指令助理 (BYOK 自備金鑰 / Ollama 本機模型)
        </span>
        <span className="badge badge-accent">
          {inTauri ? 'DPAPI 本機加密保險庫' : '瀏覽器預覽模式'}
        </span>
      </div>

      <div className="alert-banner" style={{ fontSize: '11.5px', display: 'flex', gap: '8px', alignItems: 'flex-start' }}>
        <ShieldCheck size={15} style={{ flexShrink: 0, marginTop: '1px', color: 'var(--accent)' }} />
        <div>
          <strong>隱私與確定性降級承諾：</strong>
          未設定任何 AI 金鑰時，<code>Ctrl+K</code> 指令盤、智慧檔名整理與「網路醫生」仍會以本機規則引擎運作。
          勾選隱私遮罩後，送往雲端模型前會自動遮蔽 <code>Cookie</code>、<code>Authorization</code>、
          <code>api_key</code>、URL 帳密與本機帳號路徑。
        </div>
      </div>

      {/* Saved providers */}
      {aiProviders.length > 0 && (
        <div style={{ display: 'grid', gap: '6px' }}>
          {aiProviders.map((p) => (
            <div
              key={p.id}
              style={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: '8px',
                padding: '8px 10px',
                borderRadius: '8px',
                background: 'var(--bg-elevated)',
                border: p.isActive ? '1px solid var(--accent)' : '1px solid var(--border-subtle)',
              }}
            >
              <div style={{ minWidth: 0, flex: 1 }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexWrap: 'wrap' }}>
                  <strong>{p.name}</strong>
                  <span className="badge badge-accent">{p.provider}</span>
                  <span className="mono" style={{ fontSize: '11px', color: 'var(--text-secondary)' }}>
                    {p.model}
                  </span>
                  {p.isActive && (
                    <span className="badge badge-success">
                      <CheckCircle2 size={10} /> 使用中
                    </span>
                  )}
                  {p.redactSecrets && <span className="badge">已啟用隱私遮罩</span>}
                </div>
                <div className="mono" style={{ fontSize: '11px', color: 'var(--text-tertiary)', marginTop: '2px', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                  {p.baseUrl} · Key: {p.apiKey ? '•••••••• (已加密儲存)' : '未設定'}
                </div>
              </div>

              <div style={{ display: 'flex', gap: '5px', flexShrink: 0 }}>
                {!p.isActive && (
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '26px', fontSize: '11px', padding: '0 8px' }}
                    disabled={saving}
                    onClick={() => void handleSetActive(p)}
                  >
                    設為啟用
                  </button>
                )}
                <button
                  type="button"
                  className="btn"
                  style={{ height: '26px', fontSize: '11px', padding: '0 8px' }}
                  disabled={testingId === p.id}
                  onClick={() => void handleTest(p)}
                >
                  {testingId === p.id ? <Loader2 size={12} className="spin" /> : '測試'}
                </button>
                <button
                  type="button"
                  className="btn"
                  style={{ height: '26px', fontSize: '11px', padding: '0 8px' }}
                  onClick={() => {
                    setEditing(p);
                    setTestResult(null);
                    setStatusMsg(null);
                  }}
                >
                  編輯
                </button>
                <button
                  type="button"
                  className="btn-icon btn-danger-soft"
                  title="刪除設定檔"
                  onClick={() => void deleteAiProvider(p.id)}
                >
                  <Trash2 size={13} />
                </button>
              </div>
            </div>
          ))}
        </div>
      )}

      {/* Add / Edit form */}
      <div
        style={{
          display: 'grid',
          gap: '8px',
          padding: '10px',
          borderRadius: '8px',
          background: 'var(--bg-sidebar)',
          border: '1px solid var(--border-subtle)',
        }}
      >
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
          <strong style={{ display: 'flex', alignItems: 'center', gap: '5px' }}>
            <KeyRound size={13} /> 新增或編輯 AI 模型端點
          </strong>
          <button
            type="button"
            className="btn btn-ghost"
            style={{ height: '24px', fontSize: '11px', padding: '0 8px' }}
            onClick={() => {
              setEditing(createEmptyProvider());
              setTestResult(null);
            }}
          >
            <Plus size={12} /> 重設為新設定檔
          </button>
        </div>

        <div className="form-row-2">
          <div className="form-field">
            <label>供應商類型</label>
            <select
              className="select-control"
              value={editing.provider}
              onChange={(e) => handleProviderKindChange(e.target.value as AiProviderKind)}
            >
              {(Object.keys(PROVIDER_PRESETS) as AiProviderKind[]).map((kind) => (
                <option key={kind} value={kind}>
                  {PROVIDER_PRESETS[kind].label}
                </option>
              ))}
            </select>
          </div>
          <div className="form-field">
            <label>設定檔名稱</label>
            <input
              type="text"
              className="input-control"
              placeholder="例如：我的 GPT-4o-mini / 本機 Qwen"
              value={editing.name}
              onChange={(e) => setEditing({ ...editing, name: e.target.value })}
            />
          </div>
        </div>

        <div className="form-row-2">
          <div className="form-field">
            <label>API Base URL</label>
            <input
              type="text"
              className="input-control mono"
              placeholder="https://api.openai.com/v1"
              value={editing.baseUrl}
              onChange={(e) => setEditing({ ...editing, baseUrl: e.target.value })}
            />
          </div>
          <div className="form-field">
            <label>模型名稱 (Model ID)</label>
            <input
              type="text"
              className="input-control mono"
              placeholder="gpt-4o-mini / qwen2.5:7b"
              value={editing.model}
              onChange={(e) => setEditing({ ...editing, model: e.target.value })}
            />
          </div>
        </div>

        <div className="form-field">
          <label>
            API Key {PROVIDER_PRESETS[editing.provider].requiresKey ? '(本機 DPAPI 加密保護)' : '(Ollama 本機端點可留空)'}
          </label>
          <div style={{ display: 'flex', gap: '6px' }}>
            <input
              type={showKey ? 'text' : 'password'}
              className="input-control mono"
              placeholder={
                PROVIDER_PRESETS[editing.provider].requiresKey
                  ? 'sk-... / AIza...'
                  : '本機執行無需填寫 Key'
              }
              value={editing.apiKey}
              onChange={(e) => setEditing({ ...editing, apiKey: e.target.value })}
            />
            <button
              type="button"
              className="btn-icon"
              title={showKey ? '隱藏金鑰' : '顯示金鑰'}
              onClick={() => setShowKey((v) => !v)}
            >
              {showKey ? <EyeOff size={14} /> : <Eye size={14} />}
            </button>
          </div>
        </div>

        <div style={{ display: 'flex', gap: '16px', flexWrap: 'wrap' }}>
          <label style={{ display: 'flex', alignItems: 'center', gap: '6px', cursor: 'pointer' }}>
            <input
              type="checkbox"
              checked={editing.redactSecrets}
              onChange={(e) => setEditing({ ...editing, redactSecrets: e.target.checked })}
            />
            送出前自動遮罩敏感標頭、Token 與本機路徑 (強烈建議開啟)
          </label>
          <label style={{ display: 'flex', alignItems: 'center', gap: '6px', cursor: 'pointer' }}>
            <input
              type="checkbox"
              checked={editing.isActive}
              onChange={(e) => setEditing({ ...editing, isActive: e.target.checked })}
            />
            儲存後設為目前啟用中模型
          </label>
        </div>

        <div style={{ display: 'flex', justifyContent: 'flex-end', gap: '8px', flexWrap: 'wrap' }}>
          <button
            type="button"
            className="btn"
            disabled={testingId === editing.id}
            onClick={() => void handleTest(editing)}
          >
            {testingId === editing.id ? (
              <Loader2 size={13} className="spin" />
            ) : (
              <Sparkles size={13} />
            )}
            測試 AI 連線
          </button>
          <button
            type="button"
            className="btn btn-primary"
            disabled={saving}
            onClick={() => void handleSave()}
          >
            {saving ? <Loader2 size={13} className="spin" /> : null}
            儲存設定檔
          </button>
        </div>

        {testResult && (
          <div
            className="alert-banner"
            style={{
              fontSize: '11.5px',
              padding: '6px 10px',
              borderColor: testResult.ok ? 'var(--success)' : 'var(--danger)',
              color: testResult.ok ? 'var(--success)' : 'var(--danger)',
            }}
          >
            {testResult.ok ? '連線成功' : '連線失敗'} ({testResult.latencyMs}ms)：{testResult.message}
          </div>
        )}

        {statusMsg && (
          <div style={{ fontSize: '11.5px', color: 'var(--text-secondary)' }}>{statusMsg}</div>
        )}
      </div>
    </div>
  );
};
