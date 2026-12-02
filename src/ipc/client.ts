import { Channel, invoke } from '@tauri-apps/api/core';
import type {
  AddTaskRequest,
  AddTorrentRequest,
  AiCommandAction,
  AiConnectionTestResult,
  AiDiagnosisResult,
  AiProviderConfig,
  AiSuggestedFix,
  AppUpdateInfo,
  ArchivePreviewResult,
  BackupImportSummary,
  BatchUploadResult,
  BrowseUploadTargetResult,
  BtSettings,
  CleanedFilenameResult,
  CloudExplorerTarget,
  CloudSyncResult,
  CloudSyncTargetConfig,
  CloudTransferProgress,
  CloudTransferRequest,
  CloudWatchRule,
  CloudWatchSyncReport,
  DiskSpaceInfo,
  DohProvider,
  DownloadTask,
  EngineSettings,
  FileHashesResult,
  GdriveAccountSummary,
  GdriveFileItem,
  GdriveFolderExpandResult,
  GdriveStatus,
  LanRemoteStatus,
  McpClientConfigInfo,
  MediaInstallProgress,
  MediaInterceptPayload,
  MediaProbeResult,
  MediaTaskRequest,
  MediaToolsStatus,
  MirrorProbeResult,
  ModelHubEnqueueRequest,
  ModelHubInspectResult,
  ParsedCommandRequest,
  PlatformInfo,
  ProbeRequest,
  ProbeResult,
  RcloneDriveStatus,
  RemoteBrowseQuery,
  RemoteBrowseResult,
  SiteGrabResult,
  SiteProfile,
  TaskDetailSnapshot,
  TaskTuningUpdate,
  TelegramBotConfig,
  TelegramBotStatus,
  TelemetrySnapshot,
  TorrentProbeResult,
  TorrentTaskSnapshot,
  UpdateApplyResult,
  UpdateChannel,
  UpdateProgressSnapshot,
  UploadRecord,
  WebDavEntry,
  WebDavProfile,
  WebDavUploadProgress,
} from './types';

const MEDIA_PLATFORM_DOMAINS = [
  'youtube.com',
  'youtu.be',
  'music.youtube.com',
  'bilibili.com',
  'b23.tv',
  'x.com',
  'twitter.com',
  'instagram.com',
  'tiktok.com',
  'facebook.com',
  'fb.watch',
  'twitch.tv',
  'vimeo.com',
  'soundcloud.com',
  'dailymotion.com',
  'nicovideo.jp',
];

export function isMediaPlatformUrl(rawUrl: string): boolean {
  try {
    const u = new URL(rawUrl.trim());
    const host = u.hostname.toLowerCase();
    const path = u.pathname.toLowerCase();
    if (MEDIA_PLATFORM_DOMAINS.some((d) => host === d || host.endsWith(`.${d}`))) {
      return true;
    }
    return path.endsWith('.m3u8') || path.endsWith('.mpd');
  } catch {
    return false;
  }
}

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export function getLabStreamUrl(preset: '128mb-turbo' | '256mb-extreme' | '48mb-antiban'): string {
  return `http://127.0.0.1:17890/api/v1/lab-file/${preset}`;
}

async function httpJson<T>(path: string, init?: RequestInit): Promise<T> {
  const res = await fetch(path, {
    ...init,
    headers: {
      'Content-Type': 'application/json',
      ...(init?.headers ?? {}),
    },
  });
  if (!res.ok) {
    let errText = `HTTP ${res.status}`;
    try {
      const data = (await res.json()) as { error?: string };
      if (data?.error) errText = data.error;
    } catch {
      // ignore json parse error
    }
    throw new Error(errText);
  }
  return (await res.json()) as T;
}

export async function windowClose(): Promise<void> {
  if (isTauriRuntime()) {
    try {
      const { getCurrentWindow } = await import('@tauri-apps/api/window');
      await getCurrentWindow().close();
    } catch {
      // ignore
    }
  }
}

export async function windowMinimize(): Promise<void> {
  if (isTauriRuntime()) {
    try {
      const { getCurrentWindow } = await import('@tauri-apps/api/window');
      await getCurrentWindow().minimize();
    } catch {
      // ignore
    }
  }
}

export async function windowToggleMaximize(): Promise<void> {
  if (isTauriRuntime()) {
    try {
      const { getCurrentWindow } = await import('@tauri-apps/api/window');
      await getCurrentWindow().toggleMaximize();
    } catch {
      // ignore
    }
  }
}

export async function windowHideToTray(): Promise<void> {
  if (isTauriRuntime()) {
    try {
      const { getCurrentWindow } = await import('@tauri-apps/api/window');
      await getCurrentWindow().hide();
    } catch {
      // ignore
    }
  }
}

let activeWs: WebSocket | null = null;

export const fluxClient = {
  async getPlatformInfo(): Promise<PlatformInfo> {
    if (isTauriRuntime()) {
      return invoke<PlatformInfo>('get_platform_info');
    }
    return httpJson<PlatformInfo>('/api/v1/platform');
  },

  async probeUrl(req: ProbeRequest): Promise<ProbeResult> {
    if (isTauriRuntime()) {
      return invoke<ProbeResult>('probe_url_cmd', { req });
    }
    return httpJson<ProbeResult>('/api/v1/probe', {
      method: 'POST',
      body: JSON.stringify(req),
    });
  },

  async listTasks(): Promise<DownloadTask[]> {
    if (isTauriRuntime()) {
      return invoke<DownloadTask[]>('list_tasks');
    }
    return httpJson<DownloadTask[]>('/api/v1/tasks');
  },

  async addTask(req: AddTaskRequest): Promise<DownloadTask> {
    if (isTauriRuntime()) {
      return invoke<DownloadTask>('add_task', { req });
    }
    return httpJson<DownloadTask>('/api/v1/tasks', {
      method: 'POST',
      body: JSON.stringify(req),
    });
  },

  async pauseTask(taskId: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('pause_task', { taskId });
      return;
    }
    await httpJson(`/api/v1/tasks/${encodeURIComponent(taskId)}/pause`, { method: 'POST' });
  },

  async resumeTask(taskId: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('resume_task', { taskId });
      return;
    }
    await httpJson(`/api/v1/tasks/${encodeURIComponent(taskId)}/resume`, { method: 'POST' });
  },

  async pauseAll(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('pause_all');
      return;
    }
    await httpJson('/api/v1/tasks/pause-all', { method: 'POST' });
  },

  async resumeAll(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('resume_all');
      return;
    }
    await httpJson('/api/v1/tasks/resume-all', { method: 'POST' });
  },

  async updateTaskTuning(taskId: string, update: TaskTuningUpdate): Promise<DownloadTask> {
    if (isTauriRuntime()) {
      return invoke<DownloadTask>('update_task_tuning', { taskId, update });
    }
    return httpJson<DownloadTask>(`/api/v1/tasks/${encodeURIComponent(taskId)}/tuning`, {
      method: 'PATCH',
      body: JSON.stringify(update),
    });
  },

  async getTaskDetail(taskId: string): Promise<TaskDetailSnapshot> {
    if (isTauriRuntime()) {
      return invoke<TaskDetailSnapshot>('get_task_detail', { taskId });
    }
    return httpJson<TaskDetailSnapshot>(`/api/v1/tasks/${encodeURIComponent(taskId)}/detail`);
  },

  async setInspectedTask(taskId: string | null): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('set_inspected_task', { taskId });
      return;
    }
    if (activeWs && activeWs.readyState === WebSocket.OPEN) {
      activeWs.send(JSON.stringify({ inspectTaskId: taskId }));
    } else if (taskId) {
      await httpJson(`/api/v1/tasks/${encodeURIComponent(taskId)}/detail`).catch(() => {});
    }
  },

  async deleteTask(taskId: string, deleteFiles: boolean): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('delete_task', { taskId, deleteFiles });
      return;
    }
    await httpJson(
      `/api/v1/tasks/${encodeURIComponent(taskId)}?deleteFiles=${deleteFiles ? 'true' : 'false'}`,
      { method: 'DELETE' },
    );
  },

  async getSettings(): Promise<EngineSettings> {
    if (isTauriRuntime()) {
      return invoke<EngineSettings>('get_settings');
    }
    return httpJson<EngineSettings>('/api/v1/settings');
  },

  async updateSettings(settings: EngineSettings): Promise<EngineSettings> {
    if (isTauriRuntime()) {
      return invoke<EngineSettings>('update_settings', { settings });
    }
    return httpJson<EngineSettings>('/api/v1/settings', {
      method: 'PUT',
      body: JSON.stringify(settings),
    });
  },

  async setGlobalSpeedLimit(speedLimitBps: number): Promise<EngineSettings> {
    if (isTauriRuntime()) {
      return invoke<EngineSettings>('set_global_speed_limit', { speedLimitBps });
    }
    return httpJson<EngineSettings>('/api/v1/settings/speed-limit', {
      method: 'PUT',
      body: JSON.stringify({ speedLimitBps }),
    });
  },

  async batchAddTasks(reqs: AddTaskRequest[]): Promise<DownloadTask[]> {
    if (isTauriRuntime()) {
      return invoke<DownloadTask[]>('batch_add_tasks', { reqs });
    }
    return httpJson<DownloadTask[]>('/api/v1/tasks/batch', {
      method: 'POST',
      body: JSON.stringify(reqs),
    });
  },

  async updateTaskUrl(
    taskId: string,
    newUrl: string,
    headers?: Record<string, string>,
  ): Promise<DownloadTask> {
    if (isTauriRuntime()) {
      return invoke<DownloadTask>('update_task_url', { taskId, newUrl, headers });
    }
    return httpJson<DownloadTask>(`/api/v1/tasks/${encodeURIComponent(taskId)}/url`, {
      method: 'PATCH',
      body: JSON.stringify({ url: newUrl, headers }),
    });
  },

  async getMediaToolsStatus(): Promise<MediaToolsStatus> {
    if (isTauriRuntime()) {
      return invoke<MediaToolsStatus>('get_media_tools_status');
    }
    return httpJson<MediaToolsStatus>('/api/v1/media/tools');
  },

  async installMediaTools(): Promise<MediaToolsStatus> {
    if (isTauriRuntime()) {
      return invoke<MediaToolsStatus>('install_media_tools');
    }
    return httpJson<MediaToolsStatus>('/api/v1/media/tools/install', { method: 'POST' });
  },

  async getMediaInstallProgress(): Promise<MediaInstallProgress> {
    if (isTauriRuntime()) {
      return invoke<MediaInstallProgress>('get_media_install_progress');
    }
    return httpJson<MediaInstallProgress>('/api/v1/media/tools/progress');
  },

  async probeMedia(url: string, headers: Record<string, string> = {}): Promise<MediaProbeResult> {
    if (isTauriRuntime()) {
      return invoke<MediaProbeResult>('probe_media_cmd', { url, headers });
    }
    return httpJson<MediaProbeResult>('/api/v1/media/probe', {
      method: 'POST',
      body: JSON.stringify({ url, headers }),
    });
  },

  async addMediaTask(req: MediaTaskRequest): Promise<DownloadTask> {
    if (isTauriRuntime()) {
      return invoke<DownloadTask>('add_media_task', { req });
    }
    return httpJson<DownloadTask>('/api/v1/media/tasks', {
      method: 'POST',
      body: JSON.stringify(req),
    });
  },

  async openTaskFile(taskId: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('open_task_file', { taskId });
    }
  },

  async takePendingMediaIntercept(): Promise<MediaInterceptPayload | null> {
    if (isTauriRuntime()) {
      return invoke<MediaInterceptPayload | null>('take_pending_media_intercept');
    }
    return null;
  },

  async revealTaskInFolder(taskId: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('reveal_task_in_folder', { taskId });
    }
  },

  async pickFolder(defaultPath?: string): Promise<string | null> {
    if (isTauriRuntime()) {
      return invoke<string | null>('pick_folder', { defaultPath });
    }
    return null;
  },

  async pickFiles(allowMultiple = true, defaultPath?: string): Promise<string[]> {
    if (isTauriRuntime()) {
      return invoke<string[]>('pick_files_cmd', {
        allowMultiple,
        defaultPath: defaultPath || null,
      });
    }
    return [];
  },

  async getAutostartEnabled(): Promise<boolean> {
    if (isTauriRuntime()) {
      return invoke<boolean>('get_autostart_enabled');
    }
    return false;
  },

  async setAutostartEnabled(enabled: boolean): Promise<boolean> {
    if (isTauriRuntime()) {
      return invoke<boolean>('set_autostart_enabled', { enabled });
    }
    return false;
  },

  async triggerPostCompleteAction(action: 'none' | 'shutdown' | 'sleep'): Promise<void> {
    if (action !== 'none' && isTauriRuntime()) {
      await invoke('trigger_post_complete_action', { action });
    }
  },

  async grabSiteLinks(
    url: string,
    headers?: Record<string, string>,
    password?: string,
    maxDepth = 1,
  ): Promise<SiteGrabResult> {
    if (isTauriRuntime()) {
      return invoke<SiteGrabResult>('grab_site_links_cmd', {
        url,
        headers,
        password: password || null,
        maxDepth,
      });
    }
    throw new Error('網頁全連結爬蟲僅支援於 FluxGet 桌面版執行');
  },

  async gdriveStatus(): Promise<GdriveStatus> {
    if (isTauriRuntime()) {
      return invoke<GdriveStatus>('gdrive_status_cmd');
    }
    return {
      configured: false,
      signedIn: false,
      clientId: '',
      email: null,
      displayName: null,
      storageLimit: null,
      storageUsage: null,
    };
  },

  async gdriveLogin(clientId: string, clientSecret?: string): Promise<GdriveStatus> {
    if (isTauriRuntime()) {
      return invoke<GdriveStatus>('gdrive_login_cmd', {
        clientId,
        clientSecret: clientSecret || null,
      });
    }
    throw new Error('Google 登入僅支援於 FluxGet 桌面版執行');
  },

  async gdriveLogout(): Promise<GdriveStatus> {
    if (isTauriRuntime()) {
      return invoke<GdriveStatus>('gdrive_logout_cmd');
    }
    return {
      configured: false,
      signedIn: false,
      clientId: '',
      email: null,
      displayName: null,
      storageLimit: null,
      storageUsage: null,
    };
  },

  async gdriveListFiles(folderId?: string, search?: string): Promise<GdriveFileItem[]> {
    if (isTauriRuntime()) {
      return invoke<GdriveFileItem[]>('gdrive_list_files_cmd', {
        folderId: folderId || null,
        search: search || null,
      });
    }
    return [];
  },

  async gdriveDownloadFile(
    fileId: string,
    maxConnections?: number,
    saveDir?: string,
    exportFormat?: string,
    accountId?: string,
  ): Promise<DownloadTask> {
    if (isTauriRuntime()) {
      return invoke<DownloadTask>('gdrive_download_file_cmd', {
        fileId,
        maxConnections: maxConnections ?? null,
        saveDir: saveDir || null,
        exportFormat: exportFormat || null,
        accountId: accountId || null,
      });
    }
    throw new Error('Google Drive 下載僅支援於 FluxGet 桌面版執行');
  },

  async gdriveUploadTask(
    taskId: string,
    folderId?: string,
    accountId?: string,
  ): Promise<GdriveFileItem> {
    if (isTauriRuntime()) {
      return invoke<GdriveFileItem>('gdrive_upload_task_cmd', {
        taskId,
        folderId: folderId || null,
        accountId: accountId || null,
      });
    }
    throw new Error('Google Drive 上傳僅支援於 FluxGet 桌面版執行');
  },

  async gdriveUploadPaths(
    localPaths: string[],
    folderId?: string,
    concurrency = 4,
    overwrite = false,
    accountId?: string,
  ): Promise<BatchUploadResult> {
    if (isTauriRuntime()) {
      return invoke<BatchUploadResult>('gdrive_upload_paths_cmd', {
        folderId: folderId || null,
        localPaths,
        concurrency,
        overwrite,
        accountId: accountId || null,
      });
    }
    throw new Error('Google Drive 批次多線程上傳僅支援於 FluxGet 桌面版執行');
  },

  async gdriveListAccounts(): Promise<GdriveAccountSummary[]> {
    if (isTauriRuntime()) {
      return invoke<GdriveAccountSummary[]>('gdrive_list_accounts_cmd');
    }
    return [];
  },

  async gdriveSwitchAccount(accountId: string): Promise<GdriveStatus> {
    if (isTauriRuntime()) {
      return invoke<GdriveStatus>('gdrive_switch_account_cmd', { accountId });
    }
    throw new Error('Google 帳號切換僅支援於 FluxGet 桌面版執行');
  },

  async gdriveRemoveAccount(accountId: string): Promise<GdriveStatus> {
    if (isTauriRuntime()) {
      return invoke<GdriveStatus>('gdrive_remove_account_cmd', { accountId });
    }
    throw new Error('Google 帳號移除僅支援於 FluxGet 桌面版執行');
  },

  async openDropzoneWindow(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('open_dropzone_window');
    }
  },

  async openCloudExplorerWindow(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('open_cloud_explorer_window');
    }
  },

  async focusMainWindow(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('focus_main_window');
    }
  },

  async computeTaskHashes(taskId: string): Promise<FileHashesResult> {
    if (isTauriRuntime()) {
      return invoke<FileHashesResult>('compute_task_hashes_cmd', { taskId });
    }
    throw new Error('雜湊校驗僅支援於 FluxGet 桌面版執行');
  },

  async btProbe(source: string, torrentBase64?: string | null): Promise<TorrentProbeResult> {
    if (isTauriRuntime()) {
      return invoke<TorrentProbeResult>('bt_probe_cmd', {
        source,
        torrentBase64: torrentBase64 || null,
      });
    }
    throw new Error('BT／磁力下載僅支援於 FluxGet 桌面版執行');
  },

  async btAdd(req: AddTorrentRequest): Promise<TorrentTaskSnapshot> {
    if (isTauriRuntime()) {
      return invoke<TorrentTaskSnapshot>('bt_add_cmd', { req });
    }
    throw new Error('BT／磁力下載僅支援於 FluxGet 桌面版執行');
  },

  async btList(): Promise<TorrentTaskSnapshot[]> {
    if (isTauriRuntime()) {
      return invoke<TorrentTaskSnapshot[]>('bt_list_cmd');
    }
    return [];
  },

  async btPause(id: number): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('bt_pause_cmd', { id });
    }
  },

  async btResume(id: number): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('bt_resume_cmd', { id });
    }
  },

  async btDelete(id: number, deleteFiles: boolean): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('bt_delete_cmd', { id, deleteFiles });
    }
  },

  async btUpdateFiles(id: number, onlyFiles: number[]): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('bt_update_files_cmd', { id, onlyFiles });
    }
  },

  async btGetSettings(): Promise<BtSettings> {
    if (isTauriRuntime()) {
      return invoke<BtSettings>('bt_get_settings_cmd');
    }
    return {
      uploadLimitBps: 0,
      downloadLimitBps: 0,
      seedRatioLimit: 0,
      usePublicTrackers: true,
      customTrackers: [],
    };
  },

  async btUpdateSettings(settings: BtSettings): Promise<BtSettings> {
    if (isTauriRuntime()) {
      return invoke<BtSettings>('bt_update_settings_cmd', { settings });
    }
    return settings;
  },

  async btOpenFolder(id: number): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('bt_open_folder_cmd', { id });
    }
  },

  async webdavListProfiles(): Promise<WebDavProfile[]> {
    if (isTauriRuntime()) {
      return invoke<WebDavProfile[]>('webdav_list_profiles_cmd');
    }
    return [];
  },

  async webdavSaveProfile(profile: WebDavProfile): Promise<WebDavProfile> {
    if (isTauriRuntime()) {
      return invoke<WebDavProfile>('webdav_save_profile_cmd', { profile });
    }
    throw new Error('WebDAV 伺服器管理僅支援於 FluxGet 桌面版執行');
  },

  async webdavDeleteProfile(profileId: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('webdav_delete_profile_cmd', { profileId });
    }
  },

  async webdavTest(profile: WebDavProfile): Promise<string> {
    if (isTauriRuntime()) {
      return invoke<string>('webdav_test_cmd', { profile });
    }
    throw new Error('WebDAV 連線測試僅支援於 FluxGet 桌面版執行');
  },

  async webdavListDir(profileId: string, relPath: string): Promise<WebDavEntry[]> {
    if (isTauriRuntime()) {
      return invoke<WebDavEntry[]>('webdav_list_dir_cmd', { profileId, relPath });
    }
    return [];
  },

  async webdavDownloadFile(
    profileId: string,
    relPath: string,
    filename?: string,
    saveDir?: string,
  ): Promise<DownloadTask> {
    if (isTauriRuntime()) {
      return invoke<DownloadTask>('webdav_download_file_cmd', {
        profileId,
        relPath,
        filename: filename || null,
        saveDir: saveDir || null,
      });
    }
    throw new Error('WebDAV 多線程下載僅支援於 FluxGet 桌面版執行');
  },

  async webdavUploadTask(profileId: string, taskId: string, remoteDir: string): Promise<string> {
    if (isTauriRuntime()) {
      return invoke<string>('webdav_upload_task_cmd', {
        profileId,
        taskId,
        remoteDir,
      });
    }
    throw new Error('WebDAV 上傳備份僅支援於 FluxGet 桌面版執行');
  },

  async webdavUploadPaths(
    profileId: string,
    remoteDir: string,
    localPaths: string[],
    concurrency = 6,
    overwrite = false,
  ): Promise<BatchUploadResult> {
    if (isTauriRuntime()) {
      return invoke<BatchUploadResult>('webdav_upload_paths_cmd', {
        profileId,
        remoteDir,
        localPaths,
        concurrency,
        overwrite,
      });
    }
    throw new Error('WebDAV 多線程快速上傳僅支援於 FluxGet 桌面版執行');
  },

  async getWebdavUploadProgress(): Promise<WebDavUploadProgress> {
    if (isTauriRuntime()) {
      return invoke<WebDavUploadProgress>('get_webdav_upload_progress_cmd');
    }
    return {
      uploading: false,
      filename: '',
      uploadedBytes: 0,
      totalBytes: 0,
      percent: 0,
      speedBps: 0,
    };
  },

  async listUploadRecords(): Promise<UploadRecord[]> {
    if (isTauriRuntime()) {
      return invoke<UploadRecord[]>('list_upload_records_cmd');
    }
    return [];
  },

  async deleteUploadRecord(id: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('delete_upload_record_cmd', { id });
    }
  },

  async clearFinishedUploadRecords(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('clear_finished_upload_records_cmd');
    }
  },

  async retryUploadRecord(id: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('retry_upload_record_cmd', { id });
    }
  },

  async browseUploadTarget(key: string, path = ''): Promise<BrowseUploadTargetResult> {
    if (isTauriRuntime()) {
      return invoke<BrowseUploadTargetResult>('browse_upload_target_cmd', { key, path });
    }
    throw new Error('僅支援於桌面端瀏覽目標資料夾');
  },

  async createUploadFolder(key: string, parentPath: string, folderName: string): Promise<string> {
    if (isTauriRuntime()) {
      return invoke<string>('create_upload_folder_cmd', { key, parentPath, folderName });
    }
    throw new Error('僅支援於桌面端建立資料夾');
  },

  async getDiskSpaceInfo(path?: string): Promise<DiskSpaceInfo> {
    if (isTauriRuntime()) {
      return invoke<DiskSpaceInfo>('get_disk_space_info_cmd', { path: path || null });
    }
    return { path: path ?? '', freeBytes: null, lowSpace: false };
  },

  async exportBackupBundle(passphrase?: string): Promise<string> {
    if (isTauriRuntime()) {
      return invoke<string>('export_backup_bundle_cmd', {
        passphrase: passphrase || null,
      });
    }
    throw new Error('備份匯出僅支援於 FluxGet 桌面版執行');
  },

  async importBackupBundle(
    rawJson: string,
    passphrase?: string,
  ): Promise<BackupImportSummary> {
    if (isTauriRuntime()) {
      return invoke<BackupImportSummary>('import_backup_bundle_cmd', {
        rawJson,
        passphrase: passphrase || null,
      });
    }
    throw new Error('備份還原僅支援於 FluxGet 桌面版執行');
  },

  async checkAppUpdate(manifestUrl?: string, channel?: UpdateChannel): Promise<AppUpdateInfo> {
    if (isTauriRuntime()) {
      return invoke<AppUpdateInfo>('check_app_update_cmd', {
        manifestUrl: manifestUrl || null,
        channel: channel || null,
      });
    }
    return {
      currentVersion: '1.0.0',
      latestVersion: '1.0.0',
      hasUpdate: false,
      releaseUrl: '',
      notes: '',
      channel: channel ?? 'stable',
      installMode: 'installer',
    };
  },

  async downloadAndApplyUpdate(req: {
    assetUrl: string;
    expectedSha256?: string;
    assetName?: string;
    channel?: UpdateChannel;
  }): Promise<UpdateApplyResult> {
    if (isTauriRuntime()) {
      return invoke<UpdateApplyResult>('download_and_apply_update_cmd', {
        assetUrl: req.assetUrl,
        expectedSha256: req.expectedSha256 || null,
        assetName: req.assetName || null,
        channel: req.channel || null,
      });
    }
    throw new Error('自動更新僅支援於 FluxGet 桌面版執行');
  },

  async getUpdateProgress(): Promise<UpdateProgressSnapshot> {
    if (isTauriRuntime()) {
      return invoke<UpdateProgressSnapshot>('get_update_progress_cmd');
    }
    return {
      active: false,
      stage: 'idle',
      downloadedBytes: 0,
      totalBytes: 0,
      percent: 0,
      speedBps: 0,
      error: null,
    };
  },

  async remoteBrowse(query: RemoteBrowseQuery): Promise<RemoteBrowseResult> {
    if (isTauriRuntime()) {
      return invoke<RemoteBrowseResult>('remote_browse_cmd', { query });
    }
    return {
      targetKind: query.targetKind,
      currentPath: query.folderIdOrPath || '/',
      currentLabel: query.folderIdOrPath || '/',
      parentPath: null,
      canGoUp: false,
      items: [],
      totalMatched: 0,
      nextPageToken: null,
      hasMore: false,
      fromCache: false,
      cachedAtMs: null,
      truncated: false,
    };
  },

  async siteProfileList(): Promise<SiteProfile[]> {
    if (isTauriRuntime()) {
      return invoke<SiteProfile[]>('site_profile_list_cmd');
    }
    return [];
  },

  async siteProfileSave(profile: SiteProfile): Promise<SiteProfile> {
    if (isTauriRuntime()) {
      return invoke<SiteProfile>('site_profile_save_cmd', { profile });
    }
    throw new Error('站點設定檔僅支援於 FluxGet 桌面版執行');
  },

  async siteProfileDelete(id: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('site_profile_delete_cmd', { id });
    }
  },

  async parseCurlCommand(raw: string): Promise<ParsedCommandRequest> {
    if (isTauriRuntime()) {
      return invoke<ParsedCommandRequest>('parse_curl_cmd', { raw });
    }
    throw new Error('指令解析僅支援於 FluxGet 桌面版執行');
  },

  async listCloudTargets(): Promise<CloudExplorerTarget[]> {
    if (isTauriRuntime()) {
      return invoke<CloudExplorerTarget[]>('list_cloud_targets_cmd');
    }
    return [];
  },

  async cloudTransferStart(req: CloudTransferRequest): Promise<CloudTransferProgress> {
    if (isTauriRuntime()) {
      return invoke<CloudTransferProgress>('cloud_transfer_start_cmd', { req });
    }
    throw new Error('雲端對雲端串流傳輸僅支援於 FluxGet 桌面版執行');
  },

  async cloudTransferList(): Promise<CloudTransferProgress[]> {
    if (isTauriRuntime()) {
      return invoke<CloudTransferProgress[]>('cloud_transfer_list_cmd');
    }
    return [];
  },

  async cloudTransferCancel(id: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('cloud_transfer_cancel_cmd', { id });
    }
  },

  async cloudTransferClear(): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('cloud_transfer_clear_cmd');
    }
  },

  async scanTaskDefender(taskId: string): Promise<DownloadTask> {
    if (isTauriRuntime()) {
      return invoke<DownloadTask>('scan_task_defender_cmd', { taskId });
    }
    throw new Error('Windows Defender 掃描僅支援於 FluxGet 桌面版執行');
  },

  async previewRemoteArchive(
    url: string,
    headers?: Record<string, string>,
  ): Promise<ArchivePreviewResult> {
    if (isTauriRuntime()) {
      return invoke<ArchivePreviewResult>('preview_remote_archive_cmd', {
        url,
        headers: headers ?? null,
      });
    }
    throw new Error('遠端壓縮包預覽僅支援於 FluxGet 桌面版執行');
  },

  async previewLocalArchive(opts: {
    taskId?: string;
    filePath?: string;
  }): Promise<ArchivePreviewResult> {
    if (isTauriRuntime()) {
      return invoke<ArchivePreviewResult>('preview_local_archive_cmd', {
        taskId: opts.taskId || null,
        filePath: opts.filePath || null,
      });
    }
    throw new Error('本機壓縮包預覽僅支援於 FluxGet 桌面版執行');
  },

  async probeMirrors(
    url: string,
    mirrorUrls: string[],
    headers?: Record<string, string>,
    proxyOverride?: string,
  ): Promise<MirrorProbeResult> {
    if (isTauriRuntime()) {
      return invoke<MirrorProbeResult>('probe_mirrors_cmd', {
        url,
        mirrorUrls,
        headers: headers ?? null,
        proxyOverride: proxyOverride?.trim() || null,
      });
    }
    throw new Error('多鏡像一致性探測僅支援於 FluxGet 桌面版執行');
  },

  async testDoh(
    host: string,
    provider: DohProvider,
    customUrl?: string,
  ): Promise<string[]> {
    if (isTauriRuntime()) {
      return invoke<string[]>('test_doh_cmd', {
        host,
        provider,
        customUrl: customUrl?.trim() || null,
      });
    }
    throw new Error('DoH DNS 測試僅支援於 FluxGet 桌面版執行');
  },

  async aiListProviders(): Promise<AiProviderConfig[]> {
    if (isTauriRuntime()) {
      return invoke<AiProviderConfig[]>('ai_list_providers_cmd');
    }
    return [];
  },

  async aiSaveProvider(config: AiProviderConfig): Promise<AiProviderConfig> {
    if (isTauriRuntime()) {
      return invoke<AiProviderConfig>('ai_save_provider_cmd', { config });
    }
    throw new Error('AI 設定儲存僅支援於 FluxGet 桌面版執行');
  },

  async aiDeleteProvider(id: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('ai_delete_provider_cmd', { id });
    }
  },

  async aiTestProvider(config: AiProviderConfig): Promise<AiConnectionTestResult> {
    if (isTauriRuntime()) {
      return invoke<AiConnectionTestResult>('ai_test_provider_cmd', { config });
    }
    throw new Error('AI 連線測試僅支援於 FluxGet 桌面版執行');
  },

  async aiDiagnoseTask(taskId: string, useAi = true): Promise<AiDiagnosisResult> {
    if (isTauriRuntime()) {
      return invoke<AiDiagnosisResult>('ai_diagnose_task_cmd', { taskId, useAi });
    }
    throw new Error('AI 網路醫生僅支援於 FluxGet 桌面版執行');
  },

  async aiApplyFix(taskId: string, fix: AiSuggestedFix): Promise<DownloadTask> {
    if (isTauriRuntime()) {
      return invoke<DownloadTask>('ai_apply_fix_cmd', { taskId, fix });
    }
    throw new Error('套用 AI 修復建議僅支援於 FluxGet 桌面版執行');
  },

  async aiParseCommand(
    input: string,
    execute: boolean,
    useAi: boolean,
  ): Promise<AiCommandAction> {
    if (isTauriRuntime()) {
      return invoke<AiCommandAction>('ai_parse_command_cmd', { input, execute, useAi });
    }
    throw new Error('指令列解析僅支援於 FluxGet 桌面版執行');
  },

  async aiCleanFilename(
    filename: string,
    url?: string,
    pageTitle?: string,
    useAi = true,
  ): Promise<CleanedFilenameResult> {
    if (isTauriRuntime()) {
      return invoke<CleanedFilenameResult>('ai_clean_filename_cmd', {
        filename,
        url: url || null,
        pageTitle: pageTitle || null,
        useAi,
      });
    }
    throw new Error('智慧檔名清洗僅支援於 FluxGet 桌面版執行');
  },

  async modelHubInspect(
    urlOrRepo: string,
    proxyOverride?: string,
  ): Promise<ModelHubInspectResult> {
    if (isTauriRuntime()) {
      return invoke<ModelHubInspectResult>('model_hub_inspect_cmd', {
        urlOrRepo,
        proxyOverride: proxyOverride?.trim() || null,
      });
    }
    throw new Error('Model Hub / GitHub Release 解析僅支援於 FluxGet 桌面版執行');
  },

  async modelHubEnqueue(req: ModelHubEnqueueRequest): Promise<DownloadTask[]> {
    if (isTauriRuntime()) {
      return invoke<DownloadTask[]>('model_hub_enqueue_cmd', { req });
    }
    throw new Error('Model Hub 批次加入佇列僅支援於 FluxGet 桌面版執行');
  },

  // v0.8.0: #05 Cloud Watch Folder
  async cloudWatchList(): Promise<CloudWatchRule[]> {
    if (isTauriRuntime()) {
      return invoke<CloudWatchRule[]>('cloud_watch_list_cmd');
    }
    return [];
  },

  async cloudWatchSave(rule: CloudWatchRule): Promise<CloudWatchRule> {
    if (isTauriRuntime()) {
      return invoke<CloudWatchRule>('cloud_watch_save_cmd', { rule });
    }
    throw new Error('雲端監看資料夾儲存僅支援於 FluxGet 桌面版執行');
  },

  async cloudWatchDelete(id: string): Promise<void> {
    if (isTauriRuntime()) {
      await invoke('cloud_watch_delete_cmd', { id });
    }
  },

  async cloudWatchSyncNow(id?: string): Promise<CloudWatchSyncReport[]> {
    if (isTauriRuntime()) {
      return invoke<CloudWatchSyncReport[]>('cloud_watch_sync_now_cmd', { id: id || null });
    }
    throw new Error('雲端監看立即同步僅支援於 FluxGet 桌面版執行');
  },

  // v0.8.0: #17 Telegram Bot + LAN Mobile Web Remote
  async telegramGetConfig(): Promise<TelegramBotConfig> {
    if (isTauriRuntime()) {
      return invoke<TelegramBotConfig>('telegram_get_config_cmd');
    }
    return {
      enabled: false,
      botToken: '',
      hasToken: false,
      allowedChatIds: [],
      notifyOnComplete: true,
    };
  },

  async telegramSaveConfig(cfg: TelegramBotConfig): Promise<TelegramBotConfig> {
    if (isTauriRuntime()) {
      return invoke<TelegramBotConfig>('telegram_save_config_cmd', { cfg });
    }
    throw new Error('Telegram Bot 設定僅支援於 FluxGet 桌面版執行');
  },

  async telegramStatus(): Promise<TelegramBotStatus> {
    if (isTauriRuntime()) {
      return invoke<TelegramBotStatus>('telegram_status_cmd');
    }
    return {
      enabled: false,
      running: false,
      botUsername: null,
      lastPollMs: null,
      lastError: null,
      handledCommands: 0,
      rejectedUnauthorized: 0,
    };
  },

  async telegramTestBot(botToken?: string, chatId?: number): Promise<TelegramBotStatus> {
    if (isTauriRuntime()) {
      return invoke<TelegramBotStatus>('telegram_test_bot_cmd', {
        botToken: botToken?.trim() || null,
        chatId: chatId ?? null,
      });
    }
    throw new Error('Telegram Bot 測試僅支援於 FluxGet 桌面版執行');
  },

  async lanRemoteStatus(): Promise<LanRemoteStatus> {
    if (isTauriRuntime()) {
      return invoke<LanRemoteStatus>('lan_remote_status_cmd');
    }
    return {
      enabled: false,
      listenAddr: '0.0.0.0:0',
      port: 0,
      lanIp: '127.0.0.1',
      remoteUrl: '',
      pairingToken: '',
      tokenExpiresAtMs: 0,
      activeSessions: 0,
    };
  },

  async lanRemoteSetEnabled(enabled: boolean): Promise<LanRemoteStatus> {
    if (isTauriRuntime()) {
      return invoke<LanRemoteStatus>('lan_remote_set_enabled_cmd', { enabled });
    }
    throw new Error('區網行動遙控僅支援於 FluxGet 桌面版執行');
  },

  async lanRemoteRotateToken(): Promise<LanRemoteStatus> {
    if (isTauriRuntime()) {
      return invoke<LanRemoteStatus>('lan_remote_rotate_token_cmd');
    }
    throw new Error('區網配對金鑰輪替僅支援於 FluxGet 桌面版執行');
  },

  // v0.8.0: #19 Encrypted Cross-Machine Config & Queue Sync
  async cloudSyncGetConfig(): Promise<CloudSyncTargetConfig> {
    if (isTauriRuntime()) {
      return invoke<CloudSyncTargetConfig>('cloud_sync_get_config_cmd');
    }
    return {
      enabled: false,
      targetKind: 'gdrive_appdata',
      profileId: '',
      remotePath: '/.fluxget-sync/fluxget-sync-v1.enc.json',
      autoSync: false,
      lastSyncMs: null,
      lastRevision: 0,
      lastDirection: '',
      lastError: null,
    };
  },

  async cloudSyncSaveConfig(cfg: CloudSyncTargetConfig): Promise<CloudSyncTargetConfig> {
    if (isTauriRuntime()) {
      return invoke<CloudSyncTargetConfig>('cloud_sync_save_config_cmd', { cfg });
    }
    throw new Error('跨機加密同步設定僅支援於 FluxGet 桌面版執行');
  },

  async cloudSyncPush(
    passphrase: string,
    config?: CloudSyncTargetConfig,
  ): Promise<CloudSyncResult> {
    if (isTauriRuntime()) {
      return invoke<CloudSyncResult>('cloud_sync_push_cmd', {
        passphrase,
        config: config ?? null,
      });
    }
    throw new Error('跨機加密同步推送僅支援於 FluxGet 桌面版執行');
  },

  async cloudSyncPull(
    passphrase: string,
    config?: CloudSyncTargetConfig,
  ): Promise<CloudSyncResult> {
    if (isTauriRuntime()) {
      return invoke<CloudSyncResult>('cloud_sync_pull_cmd', {
        passphrase,
        config: config ?? null,
      });
    }
    throw new Error('跨機加密同步還原僅支援於 FluxGet 桌面版執行');
  },

  // v0.8.0: #16 MCP Client Config Helper
  async mcpGetClientConfig(): Promise<McpClientConfigInfo> {
    if (isTauriRuntime()) {
      return invoke<McpClientConfigInfo>('mcp_get_client_config_cmd');
    }
    const sample = JSON.stringify(
      {
        mcpServers: {
          fluxget: {
            command: 'fluxget-daemon.exe',
            args: ['--mcp'],
          },
        },
      },
      null,
      2,
    );
    return {
      command: 'fluxget-daemon.exe',
      args: ['--mcp'],
      bridgePort: 17890,
      bridgeUrl: 'http://127.0.0.1:17890',
      claudeDesktopJson: sample,
      cursorJson: sample,
      antigravityJson: sample,
      tools: [
        'fluxget_list_tasks',
        'fluxget_add_download',
        'fluxget_pause_task',
        'fluxget_resume_task',
        'fluxget_cloud_search',
        'fluxget_model_hub_inspect',
        'fluxget_cloud_watch_sync',
      ],
    };
  },

  async rcloneStatus(): Promise<RcloneDriveStatus> {
    if (isTauriRuntime()) {
      return invoke<RcloneDriveStatus>('rclone_status_cmd');
    }
    return {
      installed: false,
      version: null,
      authorized: false,
      running: false,
      myDrivePort: 0,
      sharedPort: 0,
      myDriveProfileId: 'rclone-gdrive-mydrive',
      sharedProfileId: 'rclone-gdrive-shared',
    };
  },

  async rcloneInstall(): Promise<RcloneDriveStatus> {
    if (isTauriRuntime()) {
      return invoke<RcloneDriveStatus>('rclone_install_cmd');
    }
    throw new Error('Rclone 安裝僅支援於 FluxGet 桌面版執行');
  },

  async rcloneAuthorize(): Promise<RcloneDriveStatus> {
    if (isTauriRuntime()) {
      return invoke<RcloneDriveStatus>('rclone_authorize_cmd');
    }
    throw new Error('Rclone Google 授權僅支援於 FluxGet 桌面版執行');
  },

  async rcloneStart(): Promise<RcloneDriveStatus> {
    if (isTauriRuntime()) {
      return invoke<RcloneDriveStatus>('rclone_start_cmd');
    }
    throw new Error('Rclone 橋接僅支援於 FluxGet 桌面版執行');
  },

  async rcloneStop(): Promise<RcloneDriveStatus> {
    if (isTauriRuntime()) {
      return invoke<RcloneDriveStatus>('rclone_stop_cmd');
    }
    return this.rcloneStatus();
  },

  async rcloneLogout(): Promise<RcloneDriveStatus> {
    if (isTauriRuntime()) {
      return invoke<RcloneDriveStatus>('rclone_logout_cmd');
    }
    return this.rcloneStatus();
  },

  async gdriveExpandFolder(urlOrId: string): Promise<GdriveFolderExpandResult> {
    if (isTauriRuntime()) {
      return invoke<GdriveFolderExpandResult>('gdrive_expand_folder_cmd', { urlOrId });
    }
    throw new Error('Google Drive 資料夾展開僅支援於 FluxGet 桌面版執行');
  },

  async takePendingTorrentFile(): Promise<string | null> {
    if (isTauriRuntime()) {
      return invoke<string | null>('take_pending_torrent_file_cmd');
    }
    return null;
  },

  async readTorrentFileBase64(path: string): Promise<{ filename: string; base64: string }> {
    if (isTauriRuntime()) {
      return invoke<{ filename: string; base64: string }>('read_torrent_file_base64_cmd', { path });
    }
    throw new Error('本機種子檔案讀取僅支援於 FluxGet 桌面版執行');
  },

  async checkTorrentAssociation(): Promise<boolean> {
    if (isTauriRuntime()) {
      return invoke<boolean>('check_torrent_association_cmd');
    }
    return false;
  },

  async registerTorrentAssociation(): Promise<boolean> {
    if (isTauriRuntime()) {
      return invoke<boolean>('register_torrent_association_cmd');
    }
    throw new Error('Windows 檔案關聯設定僅支援於 FluxGet 桌面版執行');
  },

  subscribeTelemetry(
    onSnapshot: (snap: TelemetrySnapshot) => void,
    getInspectedId: () => string | null,
    onConnectChange?: (connected: boolean) => void,
  ): () => void {
    let disposed = false;

    if (isTauriRuntime()) {
      const channel = new Channel<TelemetrySnapshot>();
      channel.onmessage = (snap) => {
        if (!disposed) onSnapshot(snap);
      };
      onConnectChange?.(true);
      invoke('subscribe_telemetry', { channel }).catch(() => {
        onConnectChange?.(false);
      });
      return () => {
        disposed = true;
      };
    }

    let reconnectTimer: number | null = null;
    const connect = () => {
      if (disposed) return;
      const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
      const wsUrl = `${proto}//${window.location.host}/ws/telemetry`;
      const ws = new WebSocket(wsUrl);
      activeWs = ws;

      ws.onopen = () => {
        onConnectChange?.(true);
        const curInspect = getInspectedId();
        if (curInspect) {
          ws.send(JSON.stringify({ inspectTaskId: curInspect }));
        }
      };

      ws.onmessage = (ev) => {
        if (disposed) return;
        try {
          const snap = JSON.parse(ev.data as string) as TelemetrySnapshot;
          onSnapshot(snap);
        } catch {
          // ignore malformed frame
        }
      };

      ws.onclose = () => {
        if (activeWs === ws) activeWs = null;
        onConnectChange?.(false);
        if (!disposed) {
          reconnectTimer = window.setTimeout(connect, 1200);
        }
      };

      ws.onerror = () => {
        ws.close();
      };
    };

    connect();
    return () => {
      disposed = true;
      if (reconnectTimer !== null) window.clearTimeout(reconnectTimer);
      if (activeWs) {
        activeWs.close();
        activeWs = null;
      }
    };
  },
};

export function isMagnetOrTorrentUrl(raw: string): boolean {
  const s = raw.trim();
  if (!s) return false;
  if (s.toLowerCase().startsWith('magnet:?')) return true;
  if (/^[0-9a-fA-F]{40}$/.test(s)) return true;
  return /\.torrent(\?|$)/i.test(s);
}
