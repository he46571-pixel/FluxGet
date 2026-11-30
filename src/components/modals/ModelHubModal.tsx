import React, { useEffect, useMemo, useState } from 'react';
import {
  Boxes,
  CheckSquare,
  Download,
  FolderOpen,
  Globe,
  Loader2,
  Search,
  ShieldCheck,
  Sparkles,
  Square,
  X,
} from 'lucide-react';
import { fluxClient, isTauriRuntime } from '../../ipc/client';
import type { ModelHubFileItem, ModelHubInspectResult } from '../../ipc/types';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { formatBytes } from '../../utils/format';

export const ModelHubModal: React.FC = () => {
  const open = useDownloadStore((s) => s.modelHubOpen);
  const presetUrl = useDownloadStore((s) => s.modelHubPresetUrl);
  const closeModelHub = useDownloadStore((s) => s.closeModelHub);
  const settings = useDownloadStore((s) => s.settings);
  const showToast = useDownloadStore((s) => s.showToast);

  const inTauri = isTauriRuntime();

  const [urlOrRepo, setUrlOrRepo] = useState('');
  const [proxyOverride, setProxyOverride] = useState('');
  const [inspecting, setInspecting] = useState(false);
  const [inspectError, setInspectError] = useState<string | null>(null);
  const [result, setResult] = useState<ModelHubInspectResult | null>(null);

  const [weightsOnly, setWeightsOnly] = useState(true);
  const [nameFilter, setNameFilter] = useState('');
  const [selectedPaths, setSelectedPaths] = useState<Record<string, boolean>>({});

  const [saveDir, setSaveDir] = useState('');
  const [maxConnections, setMaxConnections] = useState(16);
  const [startImmediately, setStartImmediately] = useState(true);
  const [enqueuing, setEnqueuing] = useState(false);

  const runInspect = async (targetInput: string, proxyInput: string) => {
    const target = targetInput.trim();
    if (!target) return;
    setInspecting(true);
    setInspectError(null);
    setResult(null);
    setSelectedPaths({});
    try {
      const res = await fluxClient.modelHubInspect(target, proxyInput.trim() || undefined);
      setResult(res);
      const hasWeights = res.files.some((f) => f.isModelWeight);
      setWeightsOnly(hasWeights);
      // Preselect recommended weights or top file if small release
      const nextSel: Record<string, boolean> = {};
      if (hasWeights) {
        const firstQ4 = res.files.find(
          (f) => f.isModelWeight && /q4_k_m|q4_0/i.test(f.quantTag || f.name),
        );
        if (firstQ4) {
          nextSel[firstQ4.path] = true;
        }
      } else if (res.files.length === 1) {
        nextSel[res.files[0].path] = true;
      }
      setSelectedPaths(nextSel);
    } catch (err) {
      setInspectError(err instanceof Error ? err.message : String(err));
    } finally {
      setInspecting(false);
    }
  };

  useEffect(() => {
    if (!open) return;
    setSaveDir(settings?.defaultSaveDir ?? '');
    setMaxConnections(Math.min(32, Math.max(8, settings?.defaultMaxConnections ?? 16)));
    if (presetUrl.trim()) {
      setUrlOrRepo(presetUrl.trim());
      void runInspect(presetUrl.trim(), proxyOverride);
    }
  }, [open, presetUrl]);

  const filteredFiles = useMemo(() => {
    if (!result) return [];
    const q = nameFilter.trim().toLowerCase();
    return result.files.filter((f) => {
      if (weightsOnly && !f.isModelWeight) return false;
      if (q) {
        const hay = `${f.name} ${f.path} ${f.quantTag ?? ''} ${f.ext}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [result, weightsOnly, nameFilter]);

  const selectedItems = useMemo<ModelHubFileItem[]>(() => {
    if (!result) return [];
    return result.files.filter((f) => selectedPaths[f.path]);
  }, [result, selectedPaths]);

  const totalSelectedBytes = useMemo(
    () => selectedItems.reduce((sum, item) => sum + (item.size || 0), 0),
    [selectedItems],
  );

  if (!open) return null;

  const toggleItem = (path: string) => {
    setSelectedPaths((prev) => ({ ...prev, [path]: !prev[path] }));
  };

  const selectAllVisible = () => {
    const next = { ...selectedPaths };
    for (const f of filteredFiles) {
      next[f.path] = true;
    }
    setSelectedPaths(next);
  };

  const clearSelection = () => setSelectedPaths({});

  const handlePickSaveDir = async () => {
    try {
      const picked = await fluxClient.pickFolder(saveDir || settings?.defaultSaveDir);
      if (picked) setSaveDir(picked);
    } catch {
      // ignore
    }
  };

  const handleEnqueue = async () => {
    if (selectedItems.length === 0) return;
    setEnqueuing(true);
    setInspectError(null);
    try {
      const created = await fluxClient.modelHubEnqueue({
        items: selectedItems,
        saveDir: saveDir.trim() || undefined,
        maxConnections,
        proxyOverride: proxyOverride.trim() || undefined,
        startImmediately,
      });
      if (created.length > 0) {
        useDownloadStore.setState((state) => {
          const createdIds = new Set(created.map((t) => t.id));
          return {
            tasks: [...created, ...state.tasks.filter((t) => !createdIds.has(t.id))],
          };
        });
      }
      showToast(`已加入 ${selectedItems.length} 個 Model Hub 檔案至下載佇列`, 'success');
      closeModelHub();
    } catch (err) {
      setInspectError(err instanceof Error ? err.message : String(err));
    } finally {
      setEnqueuing(false);
    }
  };

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-label="Model Hub 與 GitHub Releases 智慧下載器"
      onClick={(e) => {
        if (e.target === e.currentTarget) closeModelHub();
      }}
    >
      <div className="modal-card" style={{ maxWidth: '860px' }}>
        <div className="modal-header">
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <Boxes size={17} style={{ color: 'var(--accent)' }} />
            <span>AI Model Hub &amp; GitHub Releases 批次解析</span>
            <span className="badge badge-accent">HuggingFace · SHA-256 · GGUF Quant</span>
          </div>
          <button type="button" className="btn-icon" onClick={closeModelHub} aria-label="關閉">
            <X size={16} />
          </button>
        </div>

        <div className="modal-body">
          {/* Input Bar */}
          <div style={{ display: 'grid', gap: '8px' }}>
            <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap' }}>
              <input
                type="text"
                className="input-control mono"
                style={{ flex: 1, minWidth: '280px' }}
                placeholder="輸入 HuggingFace Repo (如 Qwen/Qwen2.5-7B-Instruct-GGUF) 或 GitHub Releases URL"
                value={urlOrRepo}
                onChange={(e) => setUrlOrRepo(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault();
                    void runInspect(urlOrRepo, proxyOverride);
                  }
                }}
              />
              <button
                type="button"
                className="btn btn-primary"
                disabled={inspecting || !urlOrRepo.trim()}
                onClick={() => void runInspect(urlOrRepo, proxyOverride)}
              >
                {inspecting ? <Loader2 size={14} className="spin" /> : <Sparkles size={14} />}
                解析倉庫檔案
              </button>
            </div>

            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '8px', flexWrap: 'wrap', fontSize: '11.5px' }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexWrap: 'wrap' }}>
                <span style={{ color: 'var(--text-tertiary)' }}>快速範例：</span>
                {[
                  'Qwen/Qwen2.5-7B-Instruct-GGUF',
                  'ggml-org/gemma-3-1b-it-GGUF',
                  'https://github.com/yt-dlp/yt-dlp/releases/latest',
                ].map((sample) => (
                  <button
                    key={sample}
                    type="button"
                    className="btn btn-ghost"
                    style={{ height: '22px', padding: '0 8px', fontSize: '11px' }}
                    onClick={() => {
                      setUrlOrRepo(sample);
                      void runInspect(sample, proxyOverride);
                    }}
                  >
                    {sample.replace('https://github.com/', '')}
                  </button>
                ))}
              </div>
              <div style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
                <Globe size={12} style={{ color: 'var(--text-tertiary)' }} />
                <input
                  type="text"
                  className="input-control mono"
                  style={{ width: '190px', height: '26px', fontSize: '11px' }}
                  placeholder="Proxy 覆寫 (選填，如 direct)"
                  value={proxyOverride}
                  onChange={(e) => setProxyOverride(e.target.value)}
                />
              </div>
            </div>
          </div>

          {inspectError && (
            <div className="alert-banner" style={{ borderColor: 'var(--danger)', color: 'var(--danger)' }}>
              解析失敗：{inspectError}
            </div>
          )}

          {inspecting && (
            <div style={{ display: 'flex', alignItems: 'center', gap: '8px', padding: '20px 0', fontSize: '12.5px', color: 'var(--text-secondary)' }}>
              <Loader2 size={16} className="spin" /> 正在連線查詢檔案列表、檔案大小、量化標籤與 SHA-256 校驗碼...
            </div>
          )}

          {result && (
            <div className="panel-box" style={{ display: 'grid', gap: '10px', fontSize: '12px' }}>
              <div className="panel-box-header" style={{ flexWrap: 'wrap', gap: '8px' }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
                  <span className="badge badge-accent">{result.provider.toUpperCase()}</span>
                  <strong className="mono">{result.repoId || result.title}</strong>
                  {result.revisionOrTag && (
                    <span className="badge">{result.revisionOrTag}</span>
                  )}
                </div>
                <span style={{ color: 'var(--text-tertiary)', fontSize: '11.5px' }}>
                  共 {result.files.length} 個檔案
                </span>
              </div>

              {result.notes && (
                <div style={{ fontSize: '11.5px', color: 'var(--text-secondary)' }}>{result.notes}</div>
              )}

              {/* Filter toolbar */}
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
                <div style={{ display: 'flex', alignItems: 'center', gap: '10px', flexWrap: 'wrap' }}>
                  <div className="search-box" style={{ width: '220px' }}>
                    <Search size={13} />
                    <input
                      type="text"
                      placeholder="篩選檔名或量化 (如 Q4_K_M)..."
                      value={nameFilter}
                      onChange={(e) => setNameFilter(e.target.value)}
                    />
                  </div>
                  <label style={{ display: 'flex', alignItems: 'center', gap: '6px', cursor: 'pointer', fontSize: '11.5px' }}>
                    <input
                      type="checkbox"
                      checked={weightsOnly}
                      onChange={(e) => setWeightsOnly(e.target.checked)}
                    />
                    僅顯示模型權重 (.gguf / .safetensors / .onnx)
                  </label>
                </div>

                <div style={{ display: 'flex', gap: '6px' }}>
                  <button
                    type="button"
                    className="btn"
                    style={{ height: '26px', fontSize: '11px', padding: '0 8px' }}
                    onClick={selectAllVisible}
                  >
                    全選可見 ({filteredFiles.length})
                  </button>
                  <button
                    type="button"
                    className="btn btn-ghost"
                    style={{ height: '26px', fontSize: '11px', padding: '0 8px' }}
                    onClick={clearSelection}
                  >
                    清除選取
                  </button>
                </div>
              </div>

              {/* File list */}
              <div
                style={{
                  maxHeight: '280px',
                  overflowY: 'auto',
                  display: 'grid',
                  gap: '4px',
                  paddingRight: '2px',
                }}
              >
                {filteredFiles.length === 0 ? (
                  <div style={{ padding: '18px 0', textAlign: 'center', color: 'var(--text-tertiary)' }}>
                    沒有符合條件的檔案（可取消「僅顯示模型權重」查看全部檔案）。
                  </div>
                ) : (
                  filteredFiles.map((file) => {
                    const checked = Boolean(selectedPaths[file.path]);
                    return (
                      <div
                        key={file.path}
                        onClick={() => toggleItem(file.path)}
                        style={{
                          display: 'flex',
                          alignItems: 'center',
                          justifyContent: 'space-between',
                          gap: '10px',
                          padding: '7px 10px',
                          borderRadius: '8px',
                          cursor: 'pointer',
                          background: checked ? 'rgba(59, 130, 246, 0.12)' : 'var(--bg-elevated)',
                          border: checked
                            ? '1px solid var(--accent)'
                            : '1px solid var(--border-subtle)',
                        }}
                      >
                        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', minWidth: 0, flex: 1 }}>
                          {checked ? (
                            <CheckSquare size={15} style={{ color: 'var(--accent)', flexShrink: 0 }} />
                          ) : (
                            <Square size={15} style={{ color: 'var(--text-tertiary)', flexShrink: 0 }} />
                          )}
                          <div style={{ minWidth: 0, flex: 1 }}>
                            <div style={{ display: 'flex', alignItems: 'center', gap: '6px', flexWrap: 'wrap' }}>
                              <span className="mono" style={{ fontWeight: 600, wordBreak: 'break-all' }}>
                                {file.name}
                              </span>
                              {file.quantTag && (
                                <span className="badge badge-accent mono">{file.quantTag}</span>
                              )}
                              {file.isModelWeight && (
                                <span className="badge badge-success">權重</span>
                              )}
                            </div>
                            {file.sha256 && (
                              <div
                                className="mono"
                                style={{ fontSize: '10.5px', color: 'var(--text-tertiary)', marginTop: '2px' }}
                                title={`自動帶入 SHA-256 校驗：${file.sha256}`}
                              >
                                <ShieldCheck size={10} style={{ display: 'inline', marginRight: '4px' }} />
                                SHA-256: {file.sha256.slice(0, 16)}…{file.sha256.slice(-8)}
                              </div>
                            )}
                          </div>
                        </div>
                        <span className="num-tabular" style={{ fontSize: '11.5px', color: 'var(--text-secondary)', flexShrink: 0 }}>
                          {file.size > 0 ? formatBytes(file.size) : '未知'}
                        </span>
                      </div>
                    );
                  })
                )}
              </div>
            </div>
          )}

          {/* Enqueue Options */}
          {result && (
            <div className="form-row-2" style={{ alignItems: 'end' }}>
              <div className="form-field">
                <label>儲存資料夾</label>
                <div style={{ display: 'flex', gap: '6px' }}>
                  <input
                    type="text"
                    className="input-control mono"
                    placeholder="預設下載資料夾"
                    value={saveDir}
                    onChange={(e) => setSaveDir(e.target.value)}
                  />
                  {inTauri && (
                    <button type="button" className="btn" onClick={() => void handlePickSaveDir()}>
                      <FolderOpen size={14} /> 瀏覽
                    </button>
                  )}
                </div>
              </div>
              <div style={{ display: 'flex', gap: '12px', alignItems: 'center', flexWrap: 'wrap' }}>
                <div className="form-field" style={{ width: '130px' }}>
                  <label>單檔線程數</label>
                  <select
                    className="select-control"
                    value={maxConnections}
                    onChange={(e) => setMaxConnections(Number(e.target.value))}
                  >
                    <option value={8}>8 線程</option>
                    <option value={16}>16 線程</option>
                    <option value={32}>32 線程</option>
                  </select>
                </div>
                <label style={{ display: 'flex', alignItems: 'center', gap: '6px', cursor: 'pointer', fontSize: '12px', marginTop: '14px' }}>
                  <input
                    type="checkbox"
                    checked={startImmediately}
                    onChange={(e) => setStartImmediately(e.target.checked)}
                  />
                  加入後立即下載
                </label>
              </div>
            </div>
          )}
        </div>

        <div className="modal-footer">
          <span style={{ fontSize: '11.5px', color: 'var(--text-tertiary)', marginRight: 'auto' }}>
            {selectedItems.length > 0
              ? `已選 ${selectedItems.length} 個檔案 · 合計 ${formatBytes(totalSelectedBytes)}（含 SHA-256 自動校驗）`
              : '請勾選要下載的模型或 Release 資產'}
          </span>
          <button type="button" className="btn" onClick={closeModelHub}>
            取消
          </button>
          <button
            type="button"
            className="btn btn-primary"
            disabled={enqueuing || selectedItems.length === 0}
            onClick={() => void handleEnqueue()}
          >
            {enqueuing ? <Loader2 size={14} className="spin" /> : <Download size={14} />}
            批次加入下載 ({selectedItems.length})
          </button>
        </div>
      </div>
    </div>
  );
};
