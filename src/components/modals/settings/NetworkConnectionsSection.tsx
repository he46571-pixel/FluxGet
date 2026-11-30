import React from 'react';
import { FolderOpen } from 'lucide-react';
import { fluxClient } from '../../../ipc/client';
import type { EngineSettings } from '../../../ipc/types';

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
    </>
  );
};
