import React from 'react';
import { Check, FolderOpen, HardDrive } from 'lucide-react';
import {
  APP_THEMES,
  MOTION_INTENSITY_OPTIONS,
  SPEED_SMOOTHING_OPTIONS,
} from '../../../data/kineticConfig';
import { fluxClient } from '../../../ipc/client';
import type {
  AppTheme,
  DiskSpaceInfo,
  DuplicateAction,
  EngineSettings,
  MotionIntensity,
  SpeedSmoothingMode,
} from '../../../ipc/types';
import type { UiStyle } from '../../../stores/useDownloadStore';
import { formatBytes } from '../../../utils/format';

export interface GeneralSettingsSectionProps {
  readonly form: EngineSettings;
  readonly setForm: React.Dispatch<React.SetStateAction<EngineSettings | null>>;
  readonly inTauri: boolean;
  readonly diskInfo: DiskSpaceInfo | null;
  readonly setDiskInfo: React.Dispatch<React.SetStateAction<DiskSpaceInfo | null>>;
  readonly uiStyle: UiStyle;
  readonly setUiStyle: (style: UiStyle) => void;
  readonly theme: AppTheme;
  readonly setTheme: (theme: AppTheme) => void;
  readonly motionIntensity: MotionIntensity;
  readonly setMotionIntensity: (intensity: MotionIntensity) => void;
  readonly telemetryIntervalMs: number;
  readonly setTelemetryIntervalMs: (ms: number) => void;
  readonly autostart: boolean;
  readonly onToggleAutostart: (checked: boolean) => Promise<void>;
}

export const GeneralSettingsSection: React.FC<GeneralSettingsSectionProps> = ({
  form,
  setForm,
  inTauri,
  diskInfo,
  setDiskInfo,
  uiStyle,
  setUiStyle,
  theme,
  setTheme,
  motionIntensity,
  setMotionIntensity,
  telemetryIntervalMs,
  setTelemetryIntervalMs,
  autostart,
  onToggleAutostart,
}) => {
  const handlePickFolder = async () => {
    const picked = await fluxClient.pickFolder(form.defaultSaveDir);
    if (picked) {
      setForm({ ...form, defaultSaveDir: picked });
      if (inTauri) {
        void fluxClient.getDiskSpaceInfo(picked).then(setDiskInfo).catch(() => {});
      }
    }
  };

  return (
    <>
      <div className="form-field">
        <label>
          <span>預設下載根目錄</span>
          {diskInfo?.freeBytes !== null && diskInfo?.freeBytes !== undefined && (
            <span
              className="num-tabular"
              style={{
                fontSize: '11.5px',
                color: diskInfo.lowSpace ? 'var(--status-danger)' : 'var(--text-secondary)',
                display: 'inline-flex',
                alignItems: 'center',
                gap: '4px',
              }}
            >
              <HardDrive size={11} />
              剩餘空間：{formatBytes(diskInfo.freeBytes)}
              {diskInfo.lowSpace ? '（空間偏低）' : ''}
            </span>
          )}
        </label>
        <div style={{ display: 'flex', gap: '8px' }}>
          <input
            type="text"
            value={form.defaultSaveDir}
            onChange={(e) => setForm({ ...form, defaultSaveDir: e.target.value })}
            className="input-control mono"
          />
          {inTauri && (
            <button type="button" className="btn" onClick={() => void handlePickFolder()}>
              <FolderOpen size={14} /> 瀏覽...
            </button>
          )}
        </div>
      </div>

      <div className="form-row-2">
        <div className="form-field">
          <label>介面顯示語言 (Language / 多語系即時切換)</label>
          <select
            value={form.language ?? 'zh-TW'}
            onChange={(e) => setForm({ ...form, language: e.target.value })}
            className="select-control"
          >
            <option value="zh-TW">繁體中文 (台灣)</option>
            <option value="zh-CN">简体中文</option>
            <option value="en">English</option>
          </select>
        </div>
        <div className="form-field">
          <label>網路異常自動重試次數 (指數退避 3s→9s→27s)</label>
          <select
            value={String(form.autoRetryCount ?? 2)}
            onChange={(e) => setForm({ ...form, autoRetryCount: Number(e.target.value) })}
            className="select-control"
          >
            <option value="0">不自動重試 (0 次)</option>
            <option value="1">重試 1 次</option>
            <option value="2">重試 2 次（推薦）</option>
            <option value="3">重試 3 次</option>
            <option value="5">重試 5 次</option>
          </select>
        </div>
      </div>

      <div className="form-row-2">
        <div className="form-field">
          <label>偵測到同名重複檔案時的處理方式</label>
          <select
            value={form.duplicateAction ?? 'rename'}
            onChange={(e) =>
              setForm({ ...form, duplicateAction: e.target.value as DuplicateAction })
            }
            className="select-control"
          >
            <option value="rename">自動更名例如 file (1).zip（推薦）</option>
            <option value="overwrite">直接覆蓋既有舊檔</option>
            <option value="skip">略過並回報重複檔案提示</option>
          </select>
        </div>
        <div className="form-field">
          <label>已完成任務清單保留天數（僅清紀錄，不刪檔案）</label>
          <select
            value={String(form.completedRetentionDays ?? 0)}
            onChange={(e) =>
              setForm({ ...form, completedRetentionDays: Number(e.target.value) })
            }
            className="select-control"
          >
            <option value="0">永久保留（不自動清理）</option>
            <option value="7">自動清理超過 7 天的完成紀錄</option>
            <option value="30">自動清理超過 30 天的完成紀錄</option>
            <option value="90">自動清理超過 90 天的完成紀錄</option>
          </select>
        </div>
      </div>

      <div className="form-field">
        <label>視覺介面版面設計風格 (UI Layout & Theme Style)</label>
        <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: '10px' }}>
          <button
            type="button"
            className={`btn ${uiStyle === 'apple' ? 'btn-primary' : ''}`}
            style={{
              height: '42px',
              justifyContent: 'flex-start',
              padding: '0 12px',
              borderRadius: '10px',
              textAlign: 'left',
            }}
            onClick={() => setUiStyle('apple')}
          >
            <span style={{ fontSize: '18px', marginRight: '6px' }}>🍎</span>
            <div>
              <div style={{ fontWeight: 600, fontSize: '12.5px' }}>
                Apple macOS Sequoia Kinetic 動感版 (v1.0.0 預設)
              </div>
              <div style={{ fontSize: '10.5px', opacity: 0.8 }}>
                浮動毛玻璃側邊欄、動感速率波形橫幅與波浪進度條
              </div>
            </div>
          </button>

          <button
            type="button"
            className={`btn ${uiStyle === 'fluent' ? 'btn-primary' : ''}`}
            style={{
              height: '42px',
              justifyContent: 'flex-start',
              padding: '0 12px',
              borderRadius: '10px',
              textAlign: 'left',
            }}
            onClick={() => setUiStyle('fluent')}
          >
            <span style={{ fontSize: '18px', marginRight: '6px' }}>🪟</span>
            <div>
              <div style={{ fontWeight: 600, fontSize: '12.5px' }}>Windows 11 Fluent</div>
              <div style={{ fontSize: '10.5px', opacity: 0.8 }}>微軟原生 Mica 雲母、標準控制項</div>
            </div>
          </button>
        </div>
      </div>

      <div className="form-field">
        <label>介面色系佈景主題 (4 款配色即時切換)</label>
        <div className="settings-theme-grid">
          {APP_THEMES.map((item) => {
            const active = theme === item.id;
            return (
              <button
                key={item.id}
                type="button"
                className={`settings-theme-card ${active ? 'active' : ''}`}
                onClick={() => {
                  setTheme(item.id);
                  setForm({ ...form, theme: item.id });
                }}
              >
                <span className={`theme-swatch ${item.swatchClass}`} aria-hidden="true" />
                <span className="settings-theme-copy">
                  <span className="settings-theme-title">{item.label}</span>
                  <span className="settings-theme-desc">{item.description}</span>
                </span>
                {active && <Check size={14} className="theme-popover-check" />}
              </button>
            );
          })}
        </div>
      </div>

      <div className="form-row-2">
        <div className="form-field">
          <label>下載速率穩定平滑度（雙緩衝寫檔＋滑動窗除毛刺）</label>
          <select
            value={form.speedSmoothingMode ?? 'balanced'}
            onChange={(e) =>
              setForm({
                ...form,
                speedSmoothingMode: e.target.value as SpeedSmoothingMode,
              })
            }
            className="select-control"
          >
            {SPEED_SMOOTHING_OPTIONS.map((opt) => (
              <option key={opt.id} value={opt.id}>
                {opt.label}
              </option>
            ))}
          </select>
        </div>

        <div className="form-field">
          <label>介面動態特效強度（波形曲線／波浪進度／滾動數字）</label>
          <select
            value={motionIntensity}
            onChange={(e) => setMotionIntensity(e.target.value as MotionIntensity)}
            className="select-control"
          >
            {MOTION_INTENSITY_OPTIONS.map((opt) => (
              <option key={opt.id} value={opt.id}>
                {opt.label}
              </option>
            ))}
          </select>
        </div>
      </div>

      <div className="form-field">
        <label>下載數據條與即時速度更新頻率（狀態變更仍會即時同步）</label>
        <select
          value={String(telemetryIntervalMs)}
          onChange={(e) => setTelemetryIntervalMs(Number(e.target.value))}
          className="input-control"
        >
          <option value="1000">每 1 秒更新一次（預設・視覺平順不閃爍）</option>
          <option value="500">每 0.5 秒更新一次（2 Hz・流暢平衡）</option>
          <option value="250">每 0.25 秒更新一次（4 Hz・高頻即時）</option>
          <option value="100">每 0.1 秒更新一次（10 Hz・極速微觀監控）</option>
          <option value="2000">每 2 秒更新一次（低干擾省資源）</option>
          <option value="3000">每 3 秒更新一次（極致省電）</option>
        </select>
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
            checked={form.wakeLockEnabled ?? true}
            onChange={(e) => setForm({ ...form, wakeLockEnabled: e.target.checked })}
          />
          下載或 BT 進行期間防止系統進入睡眠 (Wake Lock 防休眠保護)
        </label>
        <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={form.autoResumeOnNetworkRecovery ?? true}
            onChange={(e) =>
              setForm({ ...form, autoResumeOnNetworkRecovery: e.target.checked })
            }
          />
          網路斷線／休眠喚醒恢復連線時自動續傳中斷任務
        </label>
        <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={form.slowTailEjectionEnabled ?? true}
            onChange={(e) =>
              setForm({ ...form, slowTailEjectionEnabled: e.target.checked })
            }
          />
          啟用「慢速尾段自動淘汰與競速接手 (Slow-Tail Ejection)」消除最後 1% 卡頓
        </label>
        <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={form.autoCategorize}
            onChange={(e) => setForm({ ...form, autoCategorize: e.target.checked })}
          />
          依副檔名自動歸檔至子資料夾 (Compressed / Videos / Programs / DiskImages)
        </label>
        <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={form.clipboardMonitor}
            onChange={(e) => setForm({ ...form, clipboardMonitor: e.target.checked })}
          />
          視窗取得焦點時自動偵測剪貼簿下載／影音連結並提示建立任務
        </label>
        {inTauri && (
          <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
            <input
              type="checkbox"
              checked={autostart}
              onChange={(e) => void onToggleAutostart(e.target.checked)}
            />
            開機自動啟動 FluxGet（最小化常駐系統匣）
          </label>
        )}
        <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={Boolean(form.autoExtract)}
            onChange={(e) => setForm({ ...form, autoExtract: e.target.checked })}
          />
          下載完成自動解壓縮 (.zip / .tar.gz / .tgz / .7z 至同名資料夾)
        </label>
        {form.autoExtract && (
          <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer', paddingLeft: '22px', color: 'var(--text-secondary)' }}>
            <input
              type="checkbox"
              checked={Boolean(form.autoExtractDeleteArchive)}
              onChange={(e) => setForm({ ...form, autoExtractDeleteArchive: e.target.checked })}
            />
            解壓縮成功後自動刪除原壓縮檔（節省磁碟空間）
          </label>
        )}
        <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={form.soundOnComplete ?? true}
            onChange={(e) => setForm({ ...form, soundOnComplete: e.target.checked })}
          />
          任務下載完成時播放柔和提示音效（支援無聲勿擾模式切換）
        </label>
        <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={Boolean(form.quietMode)}
            onChange={(e) => setForm({ ...form, quietMode: e.target.checked })}
          />
          啟用靜音勿擾模式（暫停完成音效與右下角完成彈窗提示）
        </label>
        <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={Boolean(form.alwaysMinimizeToTray)}
            onChange={(e) => setForm({ ...form, alwaysMinimizeToTray: e.target.checked })}
          />
          點擊右上角關閉按鈕 (X) 時總是縮小到右下角系統列常駐（未勾選＝僅於下載進行中才縮到系統列）
        </label>
        <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={form.interactiveToastEnabled ?? true}
            onChange={(e) => setForm({ ...form, interactiveToastEnabled: e.target.checked })}
          />
          下載完成發送 Windows 互動式系統通知 Toast（支援一鍵「開啟檔案／資料夾」）
        </label>
        <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={form.autoFullscreenQuietMode ?? true}
            onChange={(e) => setForm({ ...form, autoFullscreenQuietMode: e.target.checked })}
          />
          全螢幕遊戲／簡報自動安靜模式（自動靜音通知並依設定比例暫時限速）
        </label>
        {(form.autoFullscreenQuietMode ?? true) && (
          <div style={{ display: 'flex', alignItems: 'center', gap: '10px', paddingLeft: '22px', color: 'var(--text-secondary)' }}>
            <span>全螢幕期間限速比例 (對全域速限)：</span>
            <input
              type="range"
              min={5}
              max={100}
              step={5}
              value={form.fullscreenThrottlePercent ?? 20}
              onChange={(e) =>
                setForm({ ...form, fullscreenThrottlePercent: Number(e.target.value) })
              }
              className="range-slider"
              style={{ maxWidth: '150px' }}
            />
            <span className="num-tabular" style={{ fontWeight: 600 }}>
              {form.fullscreenThrottlePercent ?? 20}%
            </span>
          </div>
        )}
        <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={form.defenderScanEnabled ?? true}
            onChange={(e) => setForm({ ...form, defenderScanEnabled: e.target.checked })}
          />
          下載完成自動呼叫 Windows Defender 掃描執行檔／腳本／壓縮包 (MpCmdRun)
        </label>
        <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer' }}>
          <input
            type="checkbox"
            checked={form.motwEnabled ?? true}
            onChange={(e) => setForm({ ...form, motwEnabled: e.target.checked })}
          />
          為下載檔案寫入網路來源標記 MOTW (:Zone.Identifier) 以觸發系統安全防護
        </label>
      </div>
    </>
  );
};
