import { listen } from '@tauri-apps/api/event';
import { create } from 'zustand';
import { fluxClient, isTauriRuntime } from '../ipc/client';
import { playCompleteChime } from '../utils/sound';
import { parseBtUnifiedId } from '../utils/unifiedTasks';
import type {
  AddTaskRequest,
  AiProviderConfig,
  AiSuggestedFix,
  AppTheme,
  Category,
  CloudTransferProgress,
  CloudTransferRequest,
  CloudWatchRule,
  DownloadTask,
  EngineSettings,
  MediaInterceptPayload,
  MediaTaskRequest,
  MediaToolsStatus,
  MotionIntensity,
  PlatformInfo,
  SiteProfile,
  TaskDetailSnapshot,
  TaskTuningUpdate,
  TelemetrySnapshot,
  TorrentTaskSnapshot,
  UpdateProgressSnapshot,
  UploadRecord,
  WebDavUploadProgress,
} from '../ipc/types';
import { isValidAppTheme, THEME_CYCLE_ORDER } from '../data/kineticConfig';

export type StatusFilter = 'all' | 'active' | 'paused' | 'completed' | 'error' | 'uploads';
export type InspectorMode = 'drawer' | 'floating';
export type AddModalTab = 'direct' | 'media' | 'batch' | 'grabber';
export type PostCompleteAction = 'none' | 'shutdown' | 'sleep';
export type UiStyle = 'apple' | 'fluent';
export type CloudExplorerTab = 'browse' | 'upload' | 'transfer' | 'accounts';

export interface CloudExplorerPreset {
  targetKind?: 'gdrive' | 'webdav' | 'smb' | 'local';
  profileId?: string;
  tab?: CloudExplorerTab;
}

export interface ContextMenuState {
  taskId: string;
  x: number;
  y: number;
}

export type ArchivePreviewTarget =
  | {
      mode: 'remote';
      url: string;
      headers?: Record<string, string>;
      filename?: string;
    }
  | {
      mode: 'local';
      taskId?: string;
      filePath?: string;
      filename?: string;
    };

export interface ToastMessage {
  id: number;
  text: string;
  kind: 'info' | 'success' | 'error';
}

interface DownloadStoreState {
  connected: boolean;
  platform: PlatformInfo | null;
  settings: EngineSettings | null;
  mediaTools: MediaToolsStatus | null;
  installingMediaTools: boolean;
  tasks: DownloadTask[];
  globalSpeedBps: number;
  globalSpeedLimitBps: number;
  btActiveCount: number;
  btDownloadSpeedBps: number;
  btUploadSpeedBps: number;
  btTasks: TorrentTaskSnapshot[];
  uploadRecords: UploadRecord[];
  uploadProgress: WebDavUploadProgress | null;
  siteProfiles: SiteProfile[];
  aiProviders: AiProviderConfig[];
  updateProgress: UpdateProgressSnapshot | null;
  cloudTransfers: CloudTransferProgress[];
  fullscreenQuietActive: boolean;
  activeTaskCount: number;
  activeWorkerCount: number;
  hostPoolActive: Record<string, number>;

  // UI Navigation & Dual-Mode State
  viewMode: 'basic' | 'pro';
  theme: AppTheme;
  uiStyle: UiStyle;
  motionIntensity: MotionIntensity;
  telemetryRibbonCollapsed: boolean;
  telemetryIntervalMs: number;
  globalSpeedHistory: number[];
  activeSegmentSpeeds: number[];
  statusFilter: StatusFilter;
  categoryFilter: Category | 'all';
  searchQuery: string;

  // Batch Multi-Select & Context Menu
  selectedIds: string[];
  contextMenu: ContextMenuState | null;
  postCompleteAction: PostCompleteAction;

  // Pro Task Inspector State
  inspectedTaskId: string | null;
  inspectorMode: InspectorMode;
  inspectedDetail: TaskDetailSnapshot | null;

  // Modals
  addModalOpen: boolean;
  addModalInitialTab: AddModalTab;
  addModalPresetUrl: string;
  addModalPresetTitle: string;
  addModalPresetHeaders: Record<string, string>;
  settingsModalOpen: boolean;
  extensionGuideOpen: boolean;
  bundleModalOpen: boolean;
  googleDriveOpen: boolean;
  webdavOpen: boolean;
  webdavPresetProfileId: string;
  cloudExplorerOpen: boolean;
  cloudExplorerPreset: CloudExplorerPreset | null;
  cloudSafetyOpen: boolean;
  statsModalOpen: boolean;
  btModalOpen: boolean;
  btPresetSource: string;
  btPresetTorrentFile: { filename: string; base64: string } | null;
  toast: ToastMessage | null;
  deleteConfirmTaskIds: string[] | null;
  refreshUrlTaskId: string | null;
  archivePreviewTarget: ArchivePreviewTarget | null;
  commandPaletteOpen: boolean;
  modelHubOpen: boolean;
  modelHubPresetUrl: string;
  aiDoctorTaskId: string | null;
  cloudWatchModalOpen: boolean;
  remoteControlModalOpen: boolean;
  cloudWatchRules: CloudWatchRule[];

  // Actions
  initialize: () => () => void;
  setViewMode: (mode: 'basic' | 'pro') => void;
  setTheme: (theme: AppTheme) => void;
  toggleTheme: () => void;
  setUiStyle: (style: UiStyle) => void;
  toggleUiStyle: () => void;
  setMotionIntensity: (intensity: MotionIntensity) => void;
  setTelemetryRibbonCollapsed: (collapsed: boolean) => void;
  toggleTelemetryRibbon: () => void;
  setTelemetryIntervalMs: (ms: number) => void;
  setStatusFilter: (filter: StatusFilter) => void;
  setCategoryFilter: (cat: Category | 'all') => void;
  setSearchQuery: (q: string) => void;
  setPostCompleteAction: (action: PostCompleteAction) => void;

  toggleSelectTask: (taskId: string) => void;
  selectAllFiltered: (taskIds: string[]) => void;
  clearSelection: () => void;
  openContextMenu: (taskId: string, x: number, y: number) => void;
  closeContextMenu: () => void;

  selectInspectedTask: (taskId: string | null, mode?: InspectorMode) => Promise<void>;
  setInspectorMode: (mode: InspectorMode) => void;

  openAddModal: (
    presetUrl?: string,
    tab?: AddModalTab,
    presetHeaders?: Record<string, string>,
    presetTitle?: string,
  ) => void;
  closeAddModal: () => void;
  setSettingsModalOpen: (open: boolean) => void;
  setExtensionGuideOpen: (open: boolean) => void;
  setBundleModalOpen: (open: boolean) => void;
  setGoogleDriveOpen: (open: boolean) => void;
  setWebdavOpen: (open: boolean, presetProfileId?: string) => void;
  setCloudExplorerOpen: (open: boolean) => void;
  openCloudExplorer: (preset?: CloudExplorerPreset) => void;
  setCloudSafetyOpen: (open: boolean) => void;
  setStatsModalOpen: (open: boolean) => void;
  openArchivePreview: (target: ArchivePreviewTarget) => void;
  closeArchivePreview: () => void;
  setCommandPaletteOpen: (open: boolean) => void;
  openModelHub: (presetUrl?: string) => void;
  closeModelHub: () => void;
  openAiDoctor: (taskId: string) => void;
  closeAiDoctor: () => void;
  openBtModal: (
    presetSource?: string,
    presetTorrentFile?: { filename: string; base64: string } | null,
  ) => void;
  closeBtModal: () => void;
  showToast: (text: string, kind?: 'info' | 'success' | 'error') => void;
  openDeleteConfirm: (taskIds: string[]) => void;
  closeDeleteConfirm: () => void;
  openRefreshUrlModal: (taskId: string) => void;
  closeRefreshUrlModal: () => void;

  refreshMediaTools: () => Promise<void>;
  installMediaTools: () => Promise<MediaToolsStatus>;

  addTask: (req: AddTaskRequest) => Promise<DownloadTask>;
  batchAddTasks: (reqs: AddTaskRequest[]) => Promise<DownloadTask[]>;
  addMediaTask: (req: MediaTaskRequest) => Promise<DownloadTask>;
  updateTaskUrl: (
    taskId: string,
    newUrl: string,
    headers?: Record<string, string>,
    resumeAfter?: boolean,
  ) => Promise<DownloadTask>;
  pauseTask: (taskId: string) => Promise<void>;
  resumeTask: (taskId: string) => Promise<void>;
  pauseAll: () => Promise<void>;
  resumeAll: () => Promise<void>;
  batchPause: (taskIds: string[]) => Promise<void>;
  batchResume: (taskIds: string[]) => Promise<void>;
  deleteTask: (taskId: string, deleteFiles: boolean) => Promise<void>;
  batchDelete: (taskIds: string[], deleteFiles: boolean) => Promise<void>;
  updateTaskTuning: (taskId: string, update: TaskTuningUpdate) => Promise<void>;
  setGlobalSpeedLimit: (bps: number) => Promise<void>;
  saveSettings: (next: EngineSettings) => Promise<void>;
  refreshUploadRecords: () => Promise<void>;
  retryUploadRecord: (id: string) => Promise<void>;
  deleteUploadRecord: (id: string) => Promise<void>;
  clearFinishedUploadRecords: () => Promise<void>;
  refreshSiteProfiles: () => Promise<void>;
  saveSiteProfile: (profile: SiteProfile) => Promise<SiteProfile>;
  deleteSiteProfile: (id: string) => Promise<void>;
  setUpdateProgress: (progress: UpdateProgressSnapshot | null) => void;
  refreshCloudTransfers: () => Promise<void>;
  startCloudTransfer: (req: CloudTransferRequest) => Promise<CloudTransferProgress>;
  cancelCloudTransfer: (id: string) => Promise<void>;
  clearCloudTransfers: () => Promise<void>;
  scanTaskDefender: (taskId: string) => Promise<DownloadTask>;
  refreshAiProviders: () => Promise<void>;
  saveAiProvider: (config: AiProviderConfig) => Promise<AiProviderConfig>;
  deleteAiProvider: (id: string) => Promise<void>;
  applyAiFix: (taskId: string, fix: AiSuggestedFix) => Promise<DownloadTask>;
  setCloudWatchModalOpen: (open: boolean) => void;
  setRemoteControlModalOpen: (open: boolean) => void;
  refreshCloudWatchRules: () => Promise<void>;
  saveCloudWatchRule: (rule: CloudWatchRule) => Promise<CloudWatchRule>;
  deleteCloudWatchRule: (id: string) => Promise<void>;
  reloadAfterSync: () => Promise<void>;
}

export const useDownloadStore = create<DownloadStoreState>((set, get) => ({
  connected: false,
  platform: null,
  settings: null,
  mediaTools: null,
  installingMediaTools: false,
  tasks: [],
  globalSpeedBps: 0,
  globalSpeedLimitBps: 0,
  btActiveCount: 0,
  btDownloadSpeedBps: 0,
  btUploadSpeedBps: 0,
  btTasks: [],
  uploadRecords: [],
  uploadProgress: null,
  siteProfiles: [],
  aiProviders: [],
  updateProgress: null,
  cloudTransfers: [],
  fullscreenQuietActive: false,
  activeTaskCount: 0,
  activeWorkerCount: 0,
  hostPoolActive: {},

  viewMode: 'basic',
  theme: 'dark',
  uiStyle: 'apple',
  motionIntensity: 'full',
  telemetryRibbonCollapsed: false,
  telemetryIntervalMs: 1000,
  globalSpeedHistory: [],
  activeSegmentSpeeds: [],
  statusFilter: 'all',
  categoryFilter: 'all',
  searchQuery: '',

  selectedIds: [],
  contextMenu: null,
  postCompleteAction: 'none',

  inspectedTaskId: null,
  inspectorMode: 'drawer',
  inspectedDetail: null,

  addModalOpen: false,
  addModalInitialTab: 'direct',
  addModalPresetUrl: '',
  addModalPresetTitle: '',
  addModalPresetHeaders: {},
  settingsModalOpen: false,
  extensionGuideOpen: false,
  bundleModalOpen: false,
  googleDriveOpen: false,
  webdavOpen: false,
  webdavPresetProfileId: '',
  cloudExplorerOpen: false,
  cloudExplorerPreset: null,
  cloudSafetyOpen: false,
  statsModalOpen: false,
  btModalOpen: false,
  btPresetSource: '',
  btPresetTorrentFile: null,
  toast: null,
  deleteConfirmTaskIds: null,
  refreshUrlTaskId: null,
  archivePreviewTarget: null,
  commandPaletteOpen: false,
  modelHubOpen: false,
  modelHubPresetUrl: '',
  aiDoctorTaskId: null,
  cloudWatchModalOpen: false,
  remoteControlModalOpen: false,
  cloudWatchRules: [],

  initialize: () => {
    const initialStyle: UiStyle =
      typeof window !== 'undefined'
        ? (localStorage.getItem('fluxget_ui_style') as UiStyle) || 'apple'
        : 'apple';
    const savedThemeRaw =
      typeof window !== 'undefined' ? localStorage.getItem('fluxget_theme') : null;
    const initialTheme: AppTheme = isValidAppTheme(savedThemeRaw) ? savedThemeRaw : 'dark';
    const savedMotionRaw =
      typeof window !== 'undefined' ? localStorage.getItem('fluxget_motion_intensity') : null;
    const initialMotion: MotionIntensity =
      savedMotionRaw === 'balanced' || savedMotionRaw === 'reduced' ? savedMotionRaw : 'full';
    const initialCollapsed =
      typeof window !== 'undefined' && localStorage.getItem('fluxget_ribbon_collapsed') === 'true';
    const savedIntervalRaw =
      typeof window !== 'undefined'
        ? Number(localStorage.getItem('fluxget_telemetry_interval_ms'))
        : 1000;
    const initialIntervalMs =
      Number.isFinite(savedIntervalRaw) && savedIntervalRaw >= 100 && savedIntervalRaw <= 5000
        ? savedIntervalRaw
        : 1000;
    document.documentElement.setAttribute('data-style', initialStyle);
    document.documentElement.setAttribute('data-theme', initialTheme);
    document.documentElement.setAttribute('data-motion', initialMotion);
    set({
      uiStyle: initialStyle,
      theme: initialTheme,
      motionIntensity: initialMotion,
      telemetryRibbonCollapsed: initialCollapsed,
      telemetryIntervalMs: initialIntervalMs,
    });

    fluxClient
      .getPlatformInfo()
      .then((platform) => set({ platform }))
      .catch(() => {});

    fluxClient
      .getSettings()
      .then((settings) => {
        const viewMode = settings.viewMode === 'pro' ? 'pro' : 'basic';
        const theme: AppTheme = isValidAppTheme(settings.theme) ? settings.theme : 'dark';
        document.documentElement.setAttribute('data-theme', theme);
        if (typeof window !== 'undefined') {
          localStorage.setItem('fluxget_theme', theme);
        }
        set({
          settings,
          viewMode,
          theme,
          globalSpeedLimitBps: settings.globalSpeedLimitBps,
        });
      })
      .catch(() => {});

    fluxClient
      .listTasks()
      .then((tasks) => set({ tasks }))
      .catch(() => {});

    fluxClient
      .getMediaToolsStatus()
      .then((mediaTools) => set({ mediaTools }))
      .catch(() => {});

    let prevBusy = false;
    let lastUiCommitAt = 0;
    let prevSignature = '';
    let prevActiveIds = new Set<string>();
    let latestDeferredSnap: TelemetrySnapshot | null = null;

    const commitSnap = (snap: TelemetrySnapshot) => {
      prevSignature = snap.tasks.map((t) => `${t.id}:${t.status}`).join('|');
      lastUiCommitAt = Date.now();
      latestDeferredSnap = null;
      set((state) => {
        const nextSegSpeeds = Array.isArray(snap.activeSegmentSpeeds)
          ? snap.activeSegmentSpeeds.slice(0, 16)
          : [];
        const combinedGlobal = snap.globalSpeedBps + state.btDownloadSpeedBps;
        let nextHistory: number[];
        if (Array.isArray(snap.globalSpeedHistory) && snap.globalSpeedHistory.length > 0) {
          nextHistory = snap.globalSpeedHistory.slice(-60);
        } else if (
          snap.activeTaskCount > 0 ||
          combinedGlobal > 0 ||
          (state.globalSpeedHistory[state.globalSpeedHistory.length - 1] ?? 0) > 0
        ) {
          const prev = state.globalSpeedHistory;
          nextHistory = prev.length >= 60 ? [...prev.slice(1), combinedGlobal] : [...prev, combinedGlobal];
        } else {
          nextHistory = state.globalSpeedHistory;
        }
        return {
          tasks: snap.tasks,
          globalSpeedBps: snap.globalSpeedBps,
          globalSpeedLimitBps: snap.globalSpeedLimitBps,
          activeTaskCount: snap.activeTaskCount,
          activeWorkerCount: snap.activeWorkerCount,
          hostPoolActive: snap.hostPoolActive,
          fullscreenQuietActive: Boolean(snap.fullscreenQuietActive),
          activeSegmentSpeeds: nextSegSpeeds,
          globalSpeedHistory: nextHistory,
          inspectedDetail:
            snap.inspectedDetail && snap.inspectedDetail.taskId === state.inspectedTaskId
              ? snap.inspectedDetail
              : state.inspectedDetail,
        };
      });
    };

    const onVisibilityChange = () => {
      if (typeof document !== 'undefined' && !document.hidden && latestDeferredSnap) {
        commitSnap(latestDeferredSnap);
      }
    };
    if (typeof document !== 'undefined') {
      document.addEventListener('visibilitychange', onVisibilityChange);
    }

    const unsubscribeTelemetry = fluxClient.subscribeTelemetry(
      (snap: TelemetrySnapshot) => {
        const currentAction = get().postCompleteAction;
        const stillBusy = snap.tasks.some(
          (t) =>
            t.status === 'downloading' ||
            t.status === 'probing' ||
            t.status === 'verifying' ||
            t.status === 'queued',
        );
        const justCompleted = snap.tasks.some(
          (t) =>
            t.status === 'completed' &&
            t.completedAtMs !== null &&
            Date.now() - t.completedAtMs < 15000,
        );
        if (prevBusy && !stillBusy && justCompleted && currentAction !== 'none') {
          set({ postCompleteAction: 'none' });
          void fluxClient.triggerPostCompleteAction(currentAction).catch(() => {});
        }
        prevBusy = stillBusy;

        const newlyCompleted = snap.tasks.filter(
          (t) => t.status === 'completed' && prevActiveIds.has(t.id),
        );
        prevActiveIds = new Set(
          snap.tasks
            .filter(
              (t) =>
                t.status === 'downloading' ||
                t.status === 'probing' ||
                t.status === 'verifying' ||
                t.status === 'queued',
            )
            .map((t) => t.id),
        );
        if (newlyCompleted.length > 0) {
          const curSettings = get().settings;
          const fullscreenMuted =
            Boolean(snap.fullscreenQuietActive) && curSettings?.autoFullscreenQuietMode !== false;
          if (!curSettings?.quietMode && !fullscreenMuted) {
            const label =
              newlyCompleted.length === 1
                ? `下載完成：${newlyCompleted[0].filename}`
                : `已完成 ${newlyCompleted.length} 個下載任務`;
            get().showToast(label, 'success');
            if (curSettings?.soundOnComplete !== false) {
              playCompleteChime();
            }
          }
        }

        // P-02: Hibernate UI re-renders while window is hidden in tray or minimized
        if (typeof document !== 'undefined' && document.hidden) {
          latestDeferredSnap = snap;
          return;
        }

        const signature = snap.tasks.map((t) => `${t.id}:${t.status}`).join('|');
        const now = Date.now();
        const intervalMs = get().telemetryIntervalMs;
        if (signature !== prevSignature || now - lastUiCommitAt >= intervalMs) {
          commitSnap(snap);
        }
      },
      () => get().inspectedTaskId,
      (connected) => set({ connected }),
    );

    let unlistenMedia: (() => void) | null = null;
    let unlistenUpdateProgress: (() => void) | null = null;
    let unlistenCloudTransfer: (() => void) | null = null;
    let unlistenModelHub: (() => void) | null = null;
    if (isTauriRuntime()) {
      void listen<MediaInterceptPayload>('fluxget://media-intercept', (event) => {
        const p = event.payload;
        if (p?.url) {
          get().openAddModal(p.url, 'media', p.headers ?? {}, p.title ?? '');
        }
        void fluxClient.takePendingMediaIntercept().catch(() => {});
      }).then((fn) => {
        unlistenMedia = fn;
        void fluxClient
          .takePendingMediaIntercept()
          .then((p) => {
            if (p?.url) {
              get().openAddModal(p.url, 'media', p.headers ?? {}, p.title ?? '');
            }
          })
          .catch(() => {});
      });

      void listen<UpdateProgressSnapshot>('fluxget://update-progress', (event) => {
        if (event.payload) {
          set({ updateProgress: event.payload });
        }
      }).then((fn) => {
        unlistenUpdateProgress = fn;
      });

      void listen<CloudTransferProgress>('fluxget://cloud-transfer-progress', (event) => {
        const item = event.payload;
        if (!item?.id) return;
        set((state) => {
          const exists = state.cloudTransfers.some((t) => t.id === item.id);
          const next = exists
            ? state.cloudTransfers.map((t) => (t.id === item.id ? item : t))
            : [item, ...state.cloudTransfers];
          return { cloudTransfers: next };
        });
      }).then((fn) => {
        unlistenCloudTransfer = fn;
      });

      void listen<{ url?: string }>('fluxget://model-hub-handoff', (event) => {
        if (event.payload?.url) {
          get().openModelHub(event.payload.url);
        }
      }).then((fn) => {
        unlistenModelHub = fn;
      });

      void fluxClient
        .cloudTransferList()
        .then((list) => set({ cloudTransfers: list }))
        .catch(() => {});
    }

    let btPollTimer: number | null = null;
    if (isTauriRuntime()) {
      const pollBt = () => {
        if (typeof document !== 'undefined' && document.hidden) return;
        void fluxClient
          .btList()
          .then((list) => {
            let active = 0;
            let down = 0;
            let up = 0;
            for (const t of list) {
              if (t.state === 'live' || t.state === 'initializing') {
                active += 1;
                down += t.downloadSpeedBps;
                up += t.uploadSpeedBps;
              }
            }
            const cur = get();
            const btSig = list.map((t) => `${t.id}:${t.state}:${t.downloadedBytes}:${t.downloadSpeedBps}:${t.uploadSpeedBps}`).join('|');
            const prevSig = cur.btTasks.map((t) => `${t.id}:${t.state}:${t.downloadedBytes}:${t.downloadSpeedBps}:${t.uploadSpeedBps}`).join('|');
            if (
              btSig !== prevSig ||
              cur.btActiveCount !== active ||
              cur.btDownloadSpeedBps !== down ||
              cur.btUploadSpeedBps !== up
            ) {
              set({
                btTasks: list,
                btActiveCount: active,
                btDownloadSpeedBps: down,
                btUploadSpeedBps: up,
              });
            }
          })
          .catch(() => {});
        void fluxClient
          .listUploadRecords()
          .then((recs) => {
            const cur = get().uploadRecords;
            const sig = recs.map((r) => `${r.id}:${r.status}:${r.uploadedBytes}`).join('|');
            const prev = cur.map((r) => `${r.id}:${r.status}:${r.uploadedBytes}`).join('|');
            if (sig !== prev) {
              set({ uploadRecords: recs });
            }
          })
          .catch(() => {});
        void fluxClient
          .getWebdavUploadProgress()
          .then((prog) => {
            const prev = get().uploadProgress;
            if (
              prog.uploading ||
              (prev && prev.uploading)
            ) {
              set({ uploadProgress: prog });
            }
          })
          .catch(() => {});
      };
      pollBt();
      btPollTimer = window.setInterval(pollBt, 2000);
    }

    return () => {
      if (btPollTimer !== null) window.clearInterval(btPollTimer);
      if (typeof document !== 'undefined') {
        document.removeEventListener('visibilitychange', onVisibilityChange);
      }
      unsubscribeTelemetry();
      if (unlistenMedia) unlistenMedia();
      if (unlistenUpdateProgress) unlistenUpdateProgress();
      if (unlistenCloudTransfer) unlistenCloudTransfer();
      if (unlistenModelHub) unlistenModelHub();
    };
  },

  setViewMode: (mode) => {
    set({ viewMode: mode });
    const s = get().settings;
    if (s) {
      const updated = { ...s, viewMode: mode };
      set({ settings: updated });
      fluxClient.updateSettings(updated).catch(() => {});
    }
  },

  setTheme: (nextTheme) => {
    if (!isValidAppTheme(nextTheme)) return;
    document.documentElement.setAttribute('data-theme', nextTheme);
    if (typeof window !== 'undefined') {
      localStorage.setItem('fluxget_theme', nextTheme);
    }
    set({ theme: nextTheme });
    const s = get().settings;
    if (s) {
      const updated: EngineSettings = { ...s, theme: nextTheme };
      set({ settings: updated });
      fluxClient.updateSettings(updated).catch(() => {});
    }
  },

  toggleTheme: () => {
    const cur = get().theme;
    const idx = THEME_CYCLE_ORDER.indexOf(cur);
    const next = THEME_CYCLE_ORDER[(idx + 1) % THEME_CYCLE_ORDER.length] ?? 'dark';
    get().setTheme(next);
  },

  setMotionIntensity: (motionIntensity) => {
    if (typeof window !== 'undefined') {
      localStorage.setItem('fluxget_motion_intensity', motionIntensity);
    }
    document.documentElement.setAttribute('data-motion', motionIntensity);
    set({ motionIntensity });
  },

  setTelemetryRibbonCollapsed: (telemetryRibbonCollapsed) => {
    if (typeof window !== 'undefined') {
      localStorage.setItem('fluxget_ribbon_collapsed', String(telemetryRibbonCollapsed));
    }
    set({ telemetryRibbonCollapsed });
  },

  toggleTelemetryRibbon: () => {
    const next = !get().telemetryRibbonCollapsed;
    get().setTelemetryRibbonCollapsed(next);
  },

  setUiStyle: (uiStyle) => {
    if (typeof window !== 'undefined') {
      localStorage.setItem('fluxget_ui_style', uiStyle);
    }
    document.documentElement.setAttribute('data-style', uiStyle);
    set({ uiStyle });
  },

  toggleUiStyle: () => {
    const next: UiStyle = get().uiStyle === 'apple' ? 'fluent' : 'apple';
    if (typeof window !== 'undefined') {
      localStorage.setItem('fluxget_ui_style', next);
    }
    document.documentElement.setAttribute('data-style', next);
    set({ uiStyle: next });
  },

  setTelemetryIntervalMs: (ms) => {
    const clamped = Math.max(100, Math.min(5000, ms));
    if (typeof window !== 'undefined') {
      localStorage.setItem('fluxget_telemetry_interval_ms', String(clamped));
    }
    set({ telemetryIntervalMs: clamped });
  },

  setStatusFilter: (statusFilter) => set({ statusFilter }),
  setCategoryFilter: (categoryFilter) => set({ categoryFilter }),
  setSearchQuery: (searchQuery) => set({ searchQuery }),
  setPostCompleteAction: (postCompleteAction) => set({ postCompleteAction }),

  toggleSelectTask: (taskId) =>
    set((state) => ({
      selectedIds: state.selectedIds.includes(taskId)
        ? state.selectedIds.filter((id) => id !== taskId)
        : [...state.selectedIds, taskId],
    })),

  selectAllFiltered: (taskIds) =>
    set((state) => {
      const allSelected =
        taskIds.length > 0 && taskIds.every((id) => state.selectedIds.includes(id));
      return { selectedIds: allSelected ? [] : [...taskIds] };
    }),

  clearSelection: () => set({ selectedIds: [] }),
  openContextMenu: (taskId, x, y) => set({ contextMenu: { taskId, x, y } }),
  closeContextMenu: () => set({ contextMenu: null }),

  selectInspectedTask: async (taskId, mode) => {
    if (taskId && parseBtUnifiedId(taskId) !== null) {
      get().openBtModal('');
      return;
    }
    set((state) => ({
      inspectedTaskId: taskId,
      inspectorMode: mode ?? state.inspectorMode,
      inspectedDetail: taskId === state.inspectedTaskId ? state.inspectedDetail : null,
    }));
    await fluxClient.setInspectedTask(taskId);
    if (taskId) {
      try {
        const detail = await fluxClient.getTaskDetail(taskId);
        if (get().inspectedTaskId === taskId) {
          set({ inspectedDetail: detail });
        }
      } catch {
        // ignore
      }
    }
  },

  setInspectorMode: (inspectorMode) => set({ inspectorMode }),

  openAddModal: (presetUrl = '', tab = 'direct', presetHeaders = {}, presetTitle = '') =>
    set({
      addModalOpen: true,
      addModalInitialTab: tab,
      addModalPresetUrl: presetUrl,
      addModalPresetHeaders: presetHeaders,
      addModalPresetTitle: presetTitle,
    }),

  closeAddModal: () =>
    set({
      addModalOpen: false,
      addModalPresetUrl: '',
      addModalPresetTitle: '',
      addModalPresetHeaders: {},
    }),

  setSettingsModalOpen: (settingsModalOpen) => set({ settingsModalOpen }),
  setExtensionGuideOpen: (extensionGuideOpen) => set({ extensionGuideOpen }),
  setBundleModalOpen: (bundleModalOpen) => set({ bundleModalOpen }),
  setGoogleDriveOpen: (open) =>
    open
      ? set({
          googleDriveOpen: false,
          cloudExplorerOpen: true,
          cloudExplorerPreset: { targetKind: 'gdrive', tab: 'browse' },
        })
      : set({ googleDriveOpen: false }),
  setWebdavOpen: (open, presetProfileId = '') =>
    open
      ? set({
          webdavOpen: false,
          webdavPresetProfileId: '',
          cloudExplorerOpen: true,
          cloudExplorerPreset: {
            targetKind: 'webdav',
            profileId: presetProfileId || undefined,
            tab: 'browse',
          },
        })
      : set({ webdavOpen: false, webdavPresetProfileId: '' }),
  setCloudExplorerOpen: (cloudExplorerOpen) =>
    set({
      cloudExplorerOpen,
      ...(cloudExplorerOpen ? {} : { cloudExplorerPreset: null }),
    }),
  openCloudExplorer: (preset) =>
    set({
      cloudExplorerOpen: true,
      cloudExplorerPreset: preset ?? null,
    }),
  setCloudSafetyOpen: (cloudSafetyOpen) => set({ cloudSafetyOpen }),
  setStatsModalOpen: (statsModalOpen) => set({ statsModalOpen }),
  openArchivePreview: (archivePreviewTarget) => set({ archivePreviewTarget }),
  closeArchivePreview: () => set({ archivePreviewTarget: null }),
  setCommandPaletteOpen: (commandPaletteOpen) => set({ commandPaletteOpen }),
  openModelHub: (presetUrl = '') =>
    set({ modelHubOpen: true, modelHubPresetUrl: presetUrl }),
  closeModelHub: () => set({ modelHubOpen: false, modelHubPresetUrl: '' }),
  openAiDoctor: (taskId) => set({ aiDoctorTaskId: taskId }),
  closeAiDoctor: () => set({ aiDoctorTaskId: null }),
  openBtModal: (presetSource = '', presetTorrentFile = null) =>
    set({
      btModalOpen: true,
      btPresetSource: presetSource,
      btPresetTorrentFile: presetTorrentFile,
    }),
  closeBtModal: () => set({ btModalOpen: false, btPresetSource: '', btPresetTorrentFile: null }),
  showToast: (text, kind = 'info') => {
    const id = Date.now();
    set({ toast: { id, text, kind } });
    window.setTimeout(() => {
      if (get().toast?.id === id) {
        set({ toast: null });
      }
    }, 4000);
  },
  openDeleteConfirm: (taskIds) => set({ deleteConfirmTaskIds: taskIds }),
  closeDeleteConfirm: () => set({ deleteConfirmTaskIds: null }),
  openRefreshUrlModal: (taskId) => set({ refreshUrlTaskId: taskId }),
  closeRefreshUrlModal: () => set({ refreshUrlTaskId: null }),

  refreshMediaTools: async () => {
    const mediaTools = await fluxClient.getMediaToolsStatus();
    set({ mediaTools });
  },

  installMediaTools: async () => {
    set({ installingMediaTools: true });
    try {
      const mediaTools = await fluxClient.installMediaTools();
      set({ mediaTools });
      return mediaTools;
    } finally {
      set({ installingMediaTools: false });
    }
  },

  addTask: async (req) => {
    const created = await fluxClient.addTask(req);
    set((state) => ({
      tasks: [created, ...state.tasks.filter((t) => t.id !== created.id)],
      statusFilter:
        state.statusFilter === 'completed' || state.statusFilter === 'error' || state.statusFilter === 'paused'
          ? 'all'
          : state.statusFilter,
      categoryFilter:
        state.categoryFilter !== 'all' && state.categoryFilter !== created.category
          ? 'all'
          : state.categoryFilter,
      searchQuery: state.searchQuery ? '' : state.searchQuery,
    }));
    if (!get().inspectedTaskId) {
      void get().selectInspectedTask(created.id, 'drawer');
    }
    return created;
  },

  batchAddTasks: async (reqs) => {
    const created = await fluxClient.batchAddTasks(reqs);
    if (created.length > 0) {
      set((state) => {
        const createdIds = new Set(created.map((c) => c.id));
        return {
          tasks: [...created, ...state.tasks.filter((t) => !createdIds.has(t.id))],
          statusFilter:
            state.statusFilter === 'completed' || state.statusFilter === 'error'
              ? 'all'
              : state.statusFilter,
          categoryFilter: 'all',
          searchQuery: state.searchQuery ? '' : state.searchQuery,
        };
      });
    }
    return created;
  },

  addMediaTask: async (req) => {
    const created = await fluxClient.addMediaTask(req);
    set((state) => ({
      tasks: [created, ...state.tasks.filter((t) => t.id !== created.id)],
      statusFilter:
        state.statusFilter === 'completed' || state.statusFilter === 'error' || state.statusFilter === 'paused'
          ? 'all'
          : state.statusFilter,
      categoryFilter:
        state.categoryFilter !== 'all' && state.categoryFilter !== created.category
          ? 'all'
          : state.categoryFilter,
      searchQuery: state.searchQuery ? '' : state.searchQuery,
    }));
    if (!get().inspectedTaskId) {
      void get().selectInspectedTask(created.id, 'drawer');
    }
    return created;
  },

  updateTaskUrl: async (taskId, newUrl, headers, resumeAfter = true) => {
    let updated = await fluxClient.updateTaskUrl(taskId, newUrl, headers);
    if (resumeAfter) {
      await fluxClient.resumeTask(taskId);
      updated = { ...updated, status: 'queued', errorMessage: null };
    }
    set((state) => ({
      tasks: state.tasks.map((t) => (t.id === taskId ? updated : t)),
    }));
    return updated;
  },

  pauseTask: async (taskId) => {
    const btId = parseBtUnifiedId(taskId);
    if (btId !== null) {
      await fluxClient.btPause(btId);
      return;
    }
    await fluxClient.pauseTask(taskId);
  },

  resumeTask: async (taskId) => {
    const btId = parseBtUnifiedId(taskId);
    if (btId !== null) {
      await fluxClient.btResume(btId);
      return;
    }
    await fluxClient.resumeTask(taskId);
  },

  pauseAll: async () => {
    await fluxClient.pauseAll();
  },

  resumeAll: async () => {
    await fluxClient.resumeAll();
  },

  batchPause: async (taskIds) => {
    for (const id of taskIds) {
      await get().pauseTask(id).catch(() => {});
    }
  },

  batchResume: async (taskIds) => {
    for (const id of taskIds) {
      await get().resumeTask(id).catch(() => {});
    }
  },

  deleteTask: async (taskId, deleteFiles) => {
    const btId = parseBtUnifiedId(taskId);
    if (btId !== null) {
      await fluxClient.btDelete(btId, deleteFiles);
      set((state) => ({
        btTasks: state.btTasks.filter((t) => t.id !== btId),
        selectedIds: state.selectedIds.filter((id) => id !== taskId),
      }));
      return;
    }
    await fluxClient.deleteTask(taskId, deleteFiles);
    set((state) => ({
      tasks: state.tasks.filter((t) => t.id !== taskId),
      selectedIds: state.selectedIds.filter((id) => id !== taskId),
      inspectedTaskId: state.inspectedTaskId === taskId ? null : state.inspectedTaskId,
      inspectedDetail: state.inspectedTaskId === taskId ? null : state.inspectedDetail,
    }));
  },

  batchDelete: async (taskIds, deleteFiles) => {
    const idSet = new Set(taskIds);
    for (const id of taskIds) {
      await get().deleteTask(id, deleteFiles).catch(() => {});
    }
    set((state) => ({
      tasks: state.tasks.filter((t) => !idSet.has(t.id)),
      selectedIds: state.selectedIds.filter((id) => !idSet.has(id)),
      inspectedTaskId:
        state.inspectedTaskId && idSet.has(state.inspectedTaskId) ? null : state.inspectedTaskId,
      inspectedDetail:
        state.inspectedTaskId && idSet.has(state.inspectedTaskId) ? null : state.inspectedDetail,
    }));
  },

  updateTaskTuning: async (taskId, update) => {
    const updated = await fluxClient.updateTaskTuning(taskId, update);
    set((state) => ({
      tasks: state.tasks.map((t) => (t.id === taskId ? updated : t)),
    }));
  },

  setGlobalSpeedLimit: async (bps) => {
    const saved = await fluxClient.setGlobalSpeedLimit(bps);
    set({ settings: saved, globalSpeedLimitBps: saved.globalSpeedLimitBps });
  },

  saveSettings: async (next) => {
    const saved = await fluxClient.updateSettings(next);
    const resolvedTheme: AppTheme = isValidAppTheme(saved.theme) ? saved.theme : 'dark';
    document.documentElement.setAttribute('data-theme', resolvedTheme);
    if (typeof window !== 'undefined') {
      localStorage.setItem('fluxget_theme', resolvedTheme);
    }
    set({
      settings: saved,
      viewMode: saved.viewMode === 'pro' ? 'pro' : 'basic',
      theme: resolvedTheme,
      globalSpeedLimitBps: saved.globalSpeedLimitBps,
    });
  },

  refreshUploadRecords: async () => {
    const recs = await fluxClient.listUploadRecords();
    set({ uploadRecords: recs });
  },

  retryUploadRecord: async (id) => {
    try {
      await fluxClient.retryUploadRecord(id);
      get().showToast('已重新上傳至雲端', 'success');
    } catch (err) {
      get().showToast(err instanceof Error ? err.message : String(err), 'error');
    } finally {
      await get().refreshUploadRecords().catch(() => {});
    }
  },

  deleteUploadRecord: async (id) => {
    await fluxClient.deleteUploadRecord(id);
    set((s) => ({ uploadRecords: s.uploadRecords.filter((r) => r.id !== id) }));
  },

  clearFinishedUploadRecords: async () => {
    await fluxClient.clearFinishedUploadRecords();
    set((s) => ({ uploadRecords: s.uploadRecords.filter((r) => r.status === 'uploading') }));
  },

  refreshSiteProfiles: async () => {
    const list = await fluxClient.siteProfileList();
    set({ siteProfiles: list });
  },

  saveSiteProfile: async (profile) => {
    const saved = await fluxClient.siteProfileSave(profile);
    const list = await fluxClient.siteProfileList();
    set({ siteProfiles: list });
    return saved;
  },

  deleteSiteProfile: async (id) => {
    await fluxClient.siteProfileDelete(id);
    set((s) => ({ siteProfiles: s.siteProfiles.filter((p) => p.id !== id) }));
  },

  setUpdateProgress: (updateProgress) => set({ updateProgress }),

  refreshCloudTransfers: async () => {
    const list = await fluxClient.cloudTransferList();
    set({ cloudTransfers: list });
  },

  startCloudTransfer: async (req) => {
    const started = await fluxClient.cloudTransferStart(req);
    set((s) => ({
      cloudTransfers: [started, ...s.cloudTransfers.filter((t) => t.id !== started.id)],
    }));
    return started;
  },

  cancelCloudTransfer: async (id) => {
    await fluxClient.cloudTransferCancel(id);
    await get().refreshCloudTransfers().catch(() => {});
  },

  clearCloudTransfers: async () => {
    await fluxClient.cloudTransferClear();
    set((s) => ({
      cloudTransfers: s.cloudTransfers.filter(
        (t) => t.status === 'queued' || t.status === 'transferring',
      ),
    }));
  },

  scanTaskDefender: async (taskId) => {
    const updated = await fluxClient.scanTaskDefender(taskId);
    set((s) => ({
      tasks: s.tasks.map((t) => (t.id === taskId ? updated : t)),
    }));
    return updated;
  },

  refreshAiProviders: async () => {
    const list = await fluxClient.aiListProviders();
    set({ aiProviders: list });
  },

  saveAiProvider: async (config) => {
    const saved = await fluxClient.aiSaveProvider(config);
    const list = await fluxClient.aiListProviders();
    set({ aiProviders: list });
    return saved;
  },

  deleteAiProvider: async (id) => {
    await fluxClient.aiDeleteProvider(id);
    set((s) => ({ aiProviders: s.aiProviders.filter((p) => p.id !== id) }));
  },

  applyAiFix: async (taskId, fix) => {
    const updated = await fluxClient.aiApplyFix(taskId, fix);
    set((s) => ({
      tasks: s.tasks.map((t) => (t.id === taskId ? updated : t)),
    }));
    return updated;
  },

  setCloudWatchModalOpen: (cloudWatchModalOpen) => set({ cloudWatchModalOpen }),
  setRemoteControlModalOpen: (remoteControlModalOpen) => set({ remoteControlModalOpen }),

  refreshCloudWatchRules: async () => {
    const list = await fluxClient.cloudWatchList();
    set({ cloudWatchRules: list });
  },

  saveCloudWatchRule: async (rule) => {
    const saved = await fluxClient.cloudWatchSave(rule);
    const list = await fluxClient.cloudWatchList();
    set({ cloudWatchRules: list });
    return saved;
  },

  deleteCloudWatchRule: async (id) => {
    await fluxClient.cloudWatchDelete(id);
    set((s) => ({ cloudWatchRules: s.cloudWatchRules.filter((r) => r.id !== id) }));
  },

  reloadAfterSync: async () => {
    const [settings, tasks, cloudWatchRules] = await Promise.all([
      fluxClient.getSettings().catch(() => null),
      fluxClient.listTasks().catch(() => null),
      fluxClient.cloudWatchList().catch(() => null),
    ]);
    set((s) => ({
      settings: settings ?? s.settings,
      tasks: tasks ?? s.tasks,
      cloudWatchRules: cloudWatchRules ?? s.cloudWatchRules,
      globalSpeedLimitBps: settings ? settings.globalSpeedLimitBps : s.globalSpeedLimitBps,
    }));
  },
}));
