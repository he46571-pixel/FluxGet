import React, { useEffect, useState } from 'react';
import { Save, X } from 'lucide-react';
import { fluxClient, isTauriRuntime } from '../../ipc/client';
import type { DiskSpaceInfo, EngineSettings, WebDavProfile } from '../../ipc/types';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { CloudAndRulesSection } from './settings/CloudAndRulesSection';
import { GeneralSettingsSection } from './settings/GeneralSettingsSection';
import { MediaToolsSection } from './settings/MediaToolsSection';
import { NetworkConnectionsSection } from './settings/NetworkConnectionsSection';
import { SiteProfilesSection } from './settings/SiteProfilesSection';
import { UpdaterSection } from './settings/UpdaterSection';

import { AiSettingsSection } from './settings/AiSettingsSection';
import { CloudSyncSnapshotSection } from './settings/CloudSyncSnapshotSection';

type SettingsSectionTab =
  | 'all'
  | 'general'
  | 'network'
  | 'ai'
  | 'sites'
  | 'cloud'
  | 'media'
  | 'updater';

export const SettingsModal: React.FC = () => {
  const open = useDownloadStore((s) => s.settingsModalOpen);
  const settings = useDownloadStore((s) => s.settings);
  const platform = useDownloadStore((s) => s.platform);
  const mediaTools = useDownloadStore((s) => s.mediaTools);
  const installingMediaTools = useDownloadStore((s) => s.installingMediaTools);
  const uiStyle = useDownloadStore((s) => s.uiStyle);
  const setUiStyle = useDownloadStore((s) => s.setUiStyle);
  const theme = useDownloadStore((s) => s.theme);
  const setTheme = useDownloadStore((s) => s.setTheme);
  const motionIntensity = useDownloadStore((s) => s.motionIntensity);
  const setMotionIntensity = useDownloadStore((s) => s.setMotionIntensity);
  const telemetryIntervalMs = useDownloadStore((s) => s.telemetryIntervalMs);
  const setTelemetryIntervalMs = useDownloadStore((s) => s.setTelemetryIntervalMs);
  const setOpen = useDownloadStore((s) => s.setSettingsModalOpen);
  const saveSettings = useDownloadStore((s) => s.saveSettings);
  const installMediaTools = useDownloadStore((s) => s.installMediaTools);
  const refreshMediaTools = useDownloadStore((s) => s.refreshMediaTools);
  const addTask = useDownloadStore((s) => s.addTask);

  const [section, setSection] = useState<SettingsSectionTab>('all');
  const [form, setForm] = useState<EngineSettings | null>(null);
  const [speedMb, setSpeedMb] = useState<number>(0);
  const [autostart, setAutostart] = useState<boolean>(false);
  const [toolErr, setToolErr] = useState<string | null>(null);
  const [diskInfo, setDiskInfo] = useState<DiskSpaceInfo | null>(null);
  const [webdavProfiles, setWebdavProfiles] = useState<WebDavProfile[]>([]);

  const inTauri = isTauriRuntime();

  useEffect(() => {
    if (open && settings) {
      setForm({ ...settings });
      setSpeedMb(
        settings.globalSpeedLimitBps > 0
          ? Math.round((settings.globalSpeedLimitBps / 1_048_576) * 10) / 10
          : 0,
      );
      setToolErr(null);
      void refreshMediaTools().catch(() => {});
      if (inTauri) {
        void fluxClient
          .getAutostartEnabled()
          .then(setAutostart)
          .catch(() => {});
        void fluxClient
          .getDiskSpaceInfo(settings.defaultSaveDir)
          .then(setDiskInfo)
          .catch(() => {});
        void fluxClient
          .webdavListProfiles()
          .then(setWebdavProfiles)
          .catch(() => {});
      }
    }
  }, [open, settings, inTauri, refreshMediaTools]);

  if (!open || !form) return null;

  const handleToggleAutostart = async (checked: boolean) => {
    setAutostart(checked);
    try {
      const actual = await fluxClient.setAutostartEnabled(checked);
      setAutostart(actual);
    } catch {
      // ignore if dev runtime doesn't allow registry write
    }
  };

  const handleInstallTools = async () => {
    setToolErr(null);
    try {
      await installMediaTools();
    } catch (e) {
      setToolErr(e instanceof Error ? e.message : String(e));
    }
  };

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    await saveSettings({
      ...form,
      globalSpeedLimitBps: Math.round(speedMb * 1_048_576),
    });
    setOpen(false);
  };

  const show = (key: Exclude<SettingsSectionTab, 'all'>) =>
    section === 'all' || section === key;

  return (
    <div className="modal-backdrop" onClick={() => setOpen(false)}>
      <div
        className="modal-card"
        style={{ width: 'min(720px, 96vw)' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header" style={{ flexWrap: 'wrap', gap: '8px' }}>
          <h2>引擎偏好設定、站點認證、影音核心與更新</h2>
          <button
            type="button"
            className="btn btn-icon btn-ghost"
            onClick={() => setOpen(false)}
          >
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
          {(
            [
              { id: 'all', label: '全部設定' },
              { id: 'general', label: '一般與防休眠' },
              { id: 'network', label: '連線與排程' },
              { id: 'ai', label: 'AI 助理與金鑰' },
              { id: 'sites', label: '站點認證 (Site Profiles)' },
              { id: 'cloud', label: '雲端同步、規則與備份' },
              { id: 'media', label: '影音核心與診斷' },
              ...(inTauri ? [{ id: 'updater', label: '版本更新' } as const] : []),
            ] as const
          ).map((item) => (
            <button
              key={item.id}
              type="button"
              className={`btn ${section === item.id ? 'btn-primary' : ''}`}
              style={{ height: '26px', padding: '0 9px', fontSize: '11.5px' }}
              onClick={() => setSection(item.id)}
            >
              {item.label}
            </button>
          ))}
        </div>

        <form onSubmit={(e) => void handleSave(e)}>
          <div className="modal-body">
            {show('general') && (
              <GeneralSettingsSection
                form={form}
                setForm={setForm}
                inTauri={inTauri}
                diskInfo={diskInfo}
                setDiskInfo={setDiskInfo}
                uiStyle={uiStyle}
                setUiStyle={setUiStyle}
                theme={theme}
                setTheme={setTheme}
                motionIntensity={motionIntensity}
                setMotionIntensity={setMotionIntensity}
                telemetryIntervalMs={telemetryIntervalMs}
                setTelemetryIntervalMs={setTelemetryIntervalMs}
                autostart={autostart}
                onToggleAutostart={handleToggleAutostart}
              />
            )}

            {show('network') && (
              <NetworkConnectionsSection
                form={form}
                setForm={setForm}
                speedMb={speedMb}
                setSpeedMb={setSpeedMb}
                inTauri={inTauri}
              />
            )}

            {show('ai') && <AiSettingsSection inTauri={inTauri} />}

            {show('sites') && <SiteProfilesSection inTauri={inTauri} />}

            {show('cloud') && (
              <>
                <CloudSyncSnapshotSection webdavProfiles={webdavProfiles} inTauri={inTauri} />
                <CloudAndRulesSection
                  form={form}
                  setForm={setForm}
                  webdavProfiles={webdavProfiles}
                  inTauri={inTauri}
                  onSaveSettingsDirect={saveSettings}
                />
              </>
            )}

            {show('media') && (
              <MediaToolsSection
                form={form}
                setForm={setForm}
                inTauri={inTauri}
                mediaTools={mediaTools}
                installingMediaTools={installingMediaTools}
                toolErr={toolErr}
                onInstallTools={handleInstallTools}
                platform={platform}
                onAddLabTask={addTask}
                onCloseModal={() => setOpen(false)}
              />
            )}

            {show('updater') && (
              <UpdaterSection form={form} setForm={setForm} inTauri={inTauri} />
            )}
          </div>

          <div className="modal-footer">
            <button type="button" className="btn" onClick={() => setOpen(false)}>
              取消
            </button>
            <button type="submit" className="btn btn-primary">
              <Save size={14} /> 儲存引擎設定
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};
