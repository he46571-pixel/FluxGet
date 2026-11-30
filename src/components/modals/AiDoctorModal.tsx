import React, { useEffect, useState } from 'react';
import {
  AlertTriangle,
  Bot,
  ChevronDown,
  ChevronUp,
  Loader2,
  RefreshCw,
  Settings,
  ShieldCheck,
  Stethoscope,
  Wrench,
  X,
} from 'lucide-react';
import { fluxClient } from '../../ipc/client';
import type { AiDiagnosisResult, AiSuggestedFix } from '../../ipc/types';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { statusLabel } from '../../utils/format';

export const AiDoctorModal: React.FC = () => {
  const taskId = useDownloadStore((s) => s.aiDoctorTaskId);
  const closeAiDoctor = useDownloadStore((s) => s.closeAiDoctor);
  const tasks = useDownloadStore((s) => s.tasks);
  const aiProviders = useDownloadStore((s) => s.aiProviders);
  const applyAiFix = useDownloadStore((s) => s.applyAiFix);
  const resumeTask = useDownloadStore((s) => s.resumeTask);
  const setSettingsModalOpen = useDownloadStore((s) => s.setSettingsModalOpen);
  const showToast = useDownloadStore((s) => s.showToast);

  const task = tasks.find((t) => t.id === taskId) ?? null;
  const activeProvider = aiProviders.find((p) => p.enabled && p.isActive) ?? null;

  const [useAi, setUseAi] = useState(true);
  const [diagnosing, setDiagnosing] = useState(false);
  const [result, setResult] = useState<AiDiagnosisResult | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [showRedactedLog, setShowRedactedLog] = useState(false);
  const [applyingIdx, setApplyingIdx] = useState<number | null>(null);
  const [applySuccessMsg, setApplySuccessMsg] = useState<string | null>(null);

  const runDiagnose = async (targetId: string, aiFlag: boolean) => {
    setDiagnosing(true);
    setError(null);
    setApplySuccessMsg(null);
    try {
      const res = await fluxClient.aiDiagnoseTask(targetId, aiFlag);
      setResult(res);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setDiagnosing(false);
    }
  };

  useEffect(() => {
    if (!taskId) {
      setResult(null);
      setError(null);
      setApplySuccessMsg(null);
      setShowRedactedLog(false);
      return;
    }
    const defaultAi = aiProviders.some((p) => p.enabled && p.isActive);
    setUseAi(defaultAi);
    void runDiagnose(taskId, defaultAi);
  }, [taskId]);

  if (!taskId) return null;

  const handleApplyFix = async (fix: AiSuggestedFix, index: number) => {
    setApplyingIdx(index);
    setError(null);
    try {
      await applyAiFix(taskId, fix);
      setApplySuccessMsg(`已套用修復方案：${fix.label}`);
      showToast(`已套用「${fix.label}」`, 'success');
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setApplyingIdx(null);
    }
  };

  const handleRetryNow = async () => {
    try {
      await resumeTask(taskId);
      showToast('已重新排入下載佇列', 'info');
      closeAiDoctor();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label="AI 網路醫生診斷"
      onClick={(e) => {
        if (e.target === e.currentTarget) closeAiDoctor();
      }}
    >
      <div className="modal-card" style={{ maxWidth: '720px' }}>
        <div className="modal-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <Stethoscope size={17} style={{ color: 'var(--accent)' }} />
            <span>AI 網路醫生 · 失敗診斷與一鍵修復</span>
            <span className={`badge ${activeProvider ? 'badge-accent' : ''}`}>
              {activeProvider ? `AI: ${activeProvider.name}` : '本機規則診斷模式'}
            </span>
          </div>
          <button type="button" className="btn-icon" onClick={closeAiDoctor} aria-label="關閉">
            <X size={16} />
          </button>
        </div>

        <div className="modal-body">
          {/* Task Summary */}
          <div className="panel-box" style={{ fontSize: '12px', display: 'grid', gap: '6px' }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
              <strong style={{ wordBreak: 'break-all' }}>{task?.filename ?? taskId}</strong>
              {task && (
                <span className={`badge ${task.status === 'error' ? 'badge-danger' : 'badge-accent'}`}>
                  {statusLabel(task.status)} · {task.effectiveMaxConnections} 線程
                </span>
              )}
            </div>
            {task?.url && (
              <div className="mono" style={{ fontSize: '11px', color: 'var(--text-tertiary)', wordBreak: 'break-all' }}>
                {task.url}
              </div>
            )}
            {task?.errorMessage && (
              <div
                style={{
                  padding: '6px 10px',
                  borderRadius: '6px',
                  background: 'rgba(239, 68, 68, 0.1)',
                  color: 'var(--danger)',
                  fontSize: '11.5px',
                  wordBreak: 'break-word',
                }}
              >
                錯誤訊息：{task.errorMessage}
              </div>
            )}
          </div>

          {/* Controls */}
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
            <label style={{ display: 'flex', alignItems: 'center', gap: '6px', fontSize: '12px', cursor: 'pointer' }}>
              <input
                type="checkbox"
                checked={useAi}
                onChange={(e) => setUseAi(e.target.checked)}
              />
              <Bot size={13} />
              啟用已設定的 BYOK AI 模型進行深度診斷（無金鑰時自動降級本機規則）
            </label>
            <div style={{ display: 'flex', gap: '6px' }}>
              {!activeProvider && (
                <button
                  type="button"
                  className="btn"
                  style={{ height: '28px', fontSize: '11.5px' }}
                  onClick={() => {
                    closeAiDoctor();
                    setSettingsModalOpen(true);
                  }}
                >
                  <Settings size={12} /> 設定 AI 金鑰
                </button>
              )}
              <button
                type="button"
                className="btn btn-primary"
                style={{ height: '28px', fontSize: '11.5px' }}
                disabled={diagnosing}
                onClick={() => void runDiagnose(taskId, useAi)}
              >
                {diagnosing ? <Loader2 size={12} className="spin" /> : <RefreshCw size={12} />}
                重新診斷
              </button>
            </div>
          </div>

          {error && (
            <div className="alert-banner" style={{ borderColor: 'var(--danger)', color: 'var(--danger)' }}>
              <AlertTriangle size={14} /> 診斷過程發生錯誤：{error}
            </div>
          )}

          {applySuccessMsg && (
            <div className="alert-banner" style={{ borderColor: 'var(--success)', color: 'var(--success)' }}>
              <ShieldCheck size={14} /> {applySuccessMsg}
            </div>
          )}

          {diagnosing && !result && (
            <div style={{ display: 'flex', alignItems: 'center', gap: '8px', padding: '18px 0', color: 'var(--text-secondary)', fontSize: '12.5px' }}>
              <Loader2 size={16} className="spin" /> 正在分析連線記錄與錯誤特徵（敏感資訊已自動遮罩）...
            </div>
          )}

          {result && (
            <div style={{ display: 'grid', gap: '10px' }}>
              <div className="panel-box" style={{ display: 'grid', gap: '8px', fontSize: '12.5px' }}>
                <div className="panel-box-header">
                  <span>診斷結論：{result.summary}</span>
                  <span className={`badge ${result.usedAi ? 'badge-accent' : ''}`}>
                    {result.usedAi ? 'AI 深度分析' : '確定性規則分析'}
                  </span>
                </div>
                <div style={{ color: 'var(--text-secondary)', lineHeight: 1.55 }}>
                  <strong>根本原因推測：</strong>
                  {result.rootCause}
                </div>

                <div>
                  <button
                    type="button"
                    className="btn btn-ghost"
                    style={{ height: '24px', padding: '0 6px', fontSize: '11.5px' }}
                    onClick={() => setShowRedactedLog((v) => !v)}
                  >
                    <ShieldCheck size={12} />
                    查看隱私遮罩後的診斷摘要 (Redacted Context)
                    {showRedactedLog ? <ChevronUp size={12} /> : <ChevronDown size={12} />}
                  </button>
                  {showRedactedLog && (
                    <pre
                      className="mono"
                      style={{
                        marginTop: '6px',
                        padding: '8px 10px',
                        borderRadius: '6px',
                        background: 'var(--bg-sidebar)',
                        border: '1px solid var(--border-subtle)',
                        fontSize: '11px',
                        whiteSpace: 'pre-wrap',
                        wordBreak: 'break-word',
                        maxHeight: '160px',
                        overflowY: 'auto',
                      }}
                    >
                      {result.redactedLogPreview || '(無診斷日誌摘要)'}
                    </pre>
                  )}
                </div>
              </div>

              <div className="panel-box" style={{ display: 'grid', gap: '8px', fontSize: '12px' }}>
                <div className="panel-box-header">
                  <span style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
                    <Wrench size={14} /> 建議修復方案 ({result.suggestedFixes.length})
                  </span>
                </div>
                {result.suggestedFixes.length === 0 ? (
                  <div style={{ color: 'var(--text-tertiary)', padding: '6px 0' }}>
                    目前無自動修復動作可套用，請嘗試更新下載連結或手動檢查網路/代理。
                  </div>
                ) : (
                  result.suggestedFixes.map((fix, idx) => (
                    <div
                      key={`${fix.action}-${idx}`}
                      style={{
                        display: 'flex',
                        justifyContent: 'space-between',
                        alignItems: 'center',
                        gap: '12px',
                        padding: '8px 10px',
                        borderRadius: '8px',
                        background: 'var(--bg-elevated)',
                        border: '1px solid var(--border-subtle)',
                      }}
                    >
                      <div style={{ minWidth: 0, flex: 1 }}>
                        <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexWrap: 'wrap' }}>
                          <strong>{fix.label}</strong>
                          <span className="badge mono" style={{ fontSize: '10.5px' }}>
                            {fix.action}
                          </span>
                          {fix.maxConnections != null && (
                            <span className="badge badge-accent">
                              {fix.maxConnections} 線程
                            </span>
                          )}
                          {fix.proxyOverride && (
                            <span className="badge badge-accent mono">{fix.proxyOverride}</span>
                          )}
                        </div>
                        <div style={{ color: 'var(--text-secondary)', fontSize: '11.5px', marginTop: '3px' }}>
                          {fix.description}
                        </div>
                      </div>
                      <button
                        type="button"
                        className="btn btn-primary"
                        style={{ flexShrink: 0 }}
                        disabled={applyingIdx !== null}
                        onClick={() => void handleApplyFix(fix, idx)}
                      >
                        {applyingIdx === idx ? (
                          <Loader2 size={13} className="spin" />
                        ) : (
                          <Wrench size={13} />
                        )}
                        一鍵套用
                      </button>
                    </div>
                  ))
                )}
              </div>
            </div>
          )}
        </div>

        <div className="modal-footer">
          <button type="button" className="btn" onClick={closeAiDoctor}>
            關閉
          </button>
          <button type="button" className="btn btn-primary" onClick={() => void handleRetryNow()}>
            <RefreshCw size={13} /> 立即重試此任務
          </button>
        </div>
      </div>
    </div>
  );
};
