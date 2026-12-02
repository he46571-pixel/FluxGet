export type TaskStatus =
  | 'queued'
  | 'probing'
  | 'downloading'
  | 'paused'
  | 'verifying'
  | 'completed'
  | 'error';

export type Category =
  | 'archive'
  | 'video'
  | 'audio'
  | 'application'
  | 'diskImage'
  | 'document'
  | 'other';

export type SegmentState =
  | 'idle'
  | 'connecting'
  | 'downloading'
  | 'stealing'
  | 'backingOff'
  | 'completed'
  | 'error';

export type LogLevel = 'info' | 'success' | 'warn' | 'error';

export interface SegmentSnapshot {
  id: number;
  startOffset: number;
  currentOffset: number;
  endOffset: number;
  speedBps: number;
  state: SegmentState;
  retries: number;
  statusDetail: string;
}

export interface WorkerLogEntry {
  seq: number;
  timestampMs: number;
  level: LogLevel;
  source: string;
  message: string;
}

export interface DownloadTask {
  id: string;
  url: string;
  finalUrl: string;
  domain: string;
  filename: string;
  saveDir: string;
  category: Category;
  totalBytes: number;
  downloadedBytes: number;
  speedBps: number;
  etaSeconds: number | null;
  status: TaskStatus;
  supportsRange: boolean;
  sparseAllocated: boolean;
  etag: string | null;
  lastModified: string | null;
  mimeType: string | null;
  configuredMaxConnections: number;
  effectiveMaxConnections: number;
  activeConnections: number;
  forceMaxConnections: boolean;
  speedLimitBps: number;
  headers: Record<string, string>;
  expectedSha256: string | null;
  computedSha256: string | null;
  sha256Verified: boolean | null;
  expectedHash?: string | null;
  computedHash?: string | null;
  hashVerified?: boolean | null;
  hashAlgorithm?: string | null;
  networkInterrupted?: boolean;
  defenderScanStatus?: 'scanning' | 'clean' | 'threat' | 'skipped' | 'error' | string | null;
  defenderScanNote?: string | null;
  motwApplied?: boolean | null;
  antiBanTriggered: boolean;
  antiBanNote: string | null;
  dynamicSplitsCount: number;
  errorMessage: string | null;
  createdAtMs: number;
  completedAtMs: number | null;
  segments: SegmentSnapshot[];
  mediaOptions?: MediaTaskOptions | null;
  autoUpload?: AutoUploadTarget | null;
  autoUploadStatus?: string | null;
  autoUploadNote?: string | null;
  proxyOverride?: string | null;
  mirrorUrls?: string[];
}

export interface AutoUploadTarget {
  kind: string;
  profileId?: string;
  remoteDir?: string;
  smbPath?: string;
  smbUsername?: string;
  smbPassword?: string;
  deleteLocalAfterUpload?: boolean;
}

export interface MediaToolsStatus {
  ytDlpInstalled: boolean;
  ytDlpVersion: string | null;
  ytDlpPath: string | null;
  ffmpegInstalled: boolean;
  ffmpegVersion: string | null;
  ffmpegPath: string | null;
  binDir: string;
}

export interface MediaInstallProgress {
  installing: boolean;
  stage: string;
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
}

export interface MediaFormatOption {
  formatId: string;
  label: string;
  ext: string;
  resolution: string | null;
  fps: number | null;
  filesizeApprox: number | null;
  vcodec: string | null;
  acodec: string | null;
  isAudioOnly: boolean;
  selector: string;
}

export interface MediaPlaylistItem {
  index: number;
  title: string;
  url: string;
  durationSecs: number | null;
}

export interface MediaProbeResult {
  url: string;
  extractor: string;
  title: string;
  uploader: string | null;
  durationSecs: number | null;
  thumbnail: string | null;
  isPlaylist: boolean;
  playlistCount: number | null;
  formats: MediaFormatOption[];
  subtitles: string[];
  playlistItems?: MediaPlaylistItem[];
}

export interface MediaTaskOptions {
  formatSelector: string;
  audioOnly: boolean;
  audioFormat: string | null;
  mergeOutputFormat: string | null;
  embedSubtitles: boolean;
  subtitleLangs: string | null;
  extractor: string | null;
  thumbnail: string | null;
}

export interface MediaTaskRequest {
  url: string;
  title?: string;
  saveDir?: string;
  formatSelector: string;
  audioOnly?: boolean;
  audioFormat?: string;
  mergeOutputFormat?: string;
  embedSubtitles?: boolean;
  subtitleLangs?: string;
  headers?: Record<string, string>;
  speedLimitBps?: number;
  startImmediately?: boolean;
  extractor?: string;
  thumbnail?: string;
  autoUpload?: AutoUploadTarget | null;
}

export interface MediaInterceptPayload {
  url: string;
  pageUrl?: string;
  title?: string;
  headers?: Record<string, string>;
  isDirectStream?: boolean;
  mediaType?: string;
}

export interface TaskDetailSnapshot {
  taskId: string;
  speedHistory: number[];
  logs: WorkerLogEntry[];
}

export interface ProbeRequest {
  url: string;
  headers?: Record<string, string>;
  proxyOverride?: string | null;
  mirrorUrls?: string[];
}

export interface ProbeResult {
  url: string;
  finalUrl: string;
  domain: string;
  filename: string;
  totalBytes: number | null;
  supportsRange: boolean;
  statusCode: number;
  mimeType: string | null;
  etag: string | null;
  lastModified: string | null;
  category: Category;
  recommendedConnections: number;
}

export interface AddTaskRequest {
  url: string;
  filename?: string;
  saveDir?: string;
  category?: Category;
  maxConnections?: number;
  forceMaxConnections?: boolean;
  speedLimitBps?: number;
  headers?: Record<string, string>;
  expectedSha256?: string;
  expectedHash?: string;
  startImmediately?: boolean;
  autoUpload?: AutoUploadTarget | null;
  proxyOverride?: string | null;
  mirrorUrls?: string[];
}

export interface TaskTuningUpdate {
  maxConnections?: number;
  forceMaxConnections?: boolean;
  speedLimitBps?: number;
}

export type DuplicateAction = 'rename' | 'overwrite' | 'skip';

export interface AutoRouteRule {
  id: string;
  name: string;
  enabled: boolean;
  domainPattern: string;
  extPattern: string;
  keyword: string;
  targetDir: string;
  autoUpload?: AutoUploadTarget | null;
}

export interface DiskSpaceInfo {
  path: string;
  freeBytes: number | null;
  lowSpace: boolean;
}

export interface BackupImportSummary {
  webdavCount: number;
  rulesCount: number;
}

export type UpdateChannel = 'stable' | 'beta';

export interface AppUpdateInfo {
  currentVersion: string;
  latestVersion: string;
  hasUpdate: boolean;
  releaseUrl: string;
  notes: string;
  channel?: string;
  installMode?: string;
  assetName?: string | null;
  assetUrl?: string | null;
  assetSize?: number | null;
  expectedSha256?: string | null;
  publishedAt?: string | null;
}

export interface UpdateProgressSnapshot {
  active: boolean;
  stage: 'idle' | 'downloading' | 'verifying' | 'staging' | 'applying' | 'error' | string;
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
  speedBps: number;
  error?: string | null;
}

export interface UpdateApplyResult {
  started: boolean;
  installMode: string;
  stagedPath: string;
  sha256Verified: boolean;
  willRestart: boolean;
  message: string;
}

export interface RcloneDriveStatus {
  installed: boolean;
  version: string | null;
  authorized: boolean;
  running: boolean;
  myDrivePort: number;
  sharedPort: number;
  myDriveProfileId: string;
  sharedProfileId: string;
}

export type AppTheme = 'dark' | 'light' | 'latte' | 'mocha';
export type SpeedSmoothingMode = 'fast' | 'balanced' | 'smooth';
export type MotionIntensity = 'full' | 'balanced' | 'reduced';

export interface EngineSettings {
  defaultSaveDir: string;
  defaultMaxConnections: number;
  maxConcurrentTasks: number;
  perHostConnectionCap: number;
  globalSpeedLimitBps: number;
  autoCategorize: boolean;
  smartSizeQuota: boolean;
  gradualRampUp: boolean;
  clipboardMonitor: boolean;
  viewMode: 'basic' | 'pro';
  theme: AppTheme;
  autoExtract?: boolean;
  autoExtractDeleteArchive?: boolean;
  webhookUrl?: string;
  postDownloadScript?: string;
  duplicateAction?: DuplicateAction;
  completedRetentionDays?: number;
  routeRules?: AutoRouteRule[];
  cookieBrowser?: string;
  cookieFile?: string;
  smbProfiles?: SmbProfile[];
  scheduleEnabled?: boolean;
  scheduleStartHour?: number;
  scheduleEndHour?: number;
  scheduleOffpeakLimitBps?: number;
  schedulePeakLimitBps?: number;
  scheduleAutoResume?: boolean;
  watchFolderEnabled?: boolean;
  watchFolderDir?: string;
  soundOnComplete?: boolean;
  quietMode?: boolean;
  autoRetryCount?: number;
  language?: string;
  autoUploadTarget?: AutoUploadTarget | null;
  alwaysMinimizeToTray?: boolean;
  wakeLockEnabled?: boolean;
  slowTailEjectionEnabled?: boolean;
  autoResumeOnNetworkRecovery?: boolean;
  updateChannel?: UpdateChannel;
  interactiveToastEnabled?: boolean;
  autoFullscreenQuietMode?: boolean;
  fullscreenThrottlePercent?: number;
  defenderScanEnabled?: boolean;
  motwEnabled?: boolean;
  proxyRules?: ProxyRule[];
  defaultProxy?: string;
  dohEnabled?: boolean;
  dohProvider?: DohProvider;
  dohCustomUrl?: string;
  preferHttp3?: boolean;
  speedSmoothingMode?: SpeedSmoothingMode;
}

export interface FileHashesResult {
  filePath: string;
  sizeBytes: number;
  sha256: string;
  sha512: string;
  crc32: string;
}

export interface PlatformInfo {
  osFamily: string;
  osDisplay: string;
  osBuild: number;
  isWindows11: boolean;
  isWindows10: boolean;
  backdropStrategy: string;
  sparseIoStrategy: string;
  systemProxy: string | null;
  bridgePort: number;
  http3Supported?: boolean;
}

export interface TelemetrySnapshot {
  timestampMs: number;
  globalSpeedBps: number;
  globalSpeedLimitBps: number;
  activeTaskCount: number;
  activeWorkerCount: number;
  hostPoolActive: Record<string, number>;
  tasks: DownloadTask[];
  inspectedDetail: TaskDetailSnapshot | null;
  fullscreenQuietActive?: boolean;
  activeSegmentSpeeds?: number[];
  globalSpeedHistory?: number[];
}

export interface GrabbedLinkItem {
  url: string;
  filename: string;
  ext: string;
  group: string;
  category: Category;
  sizeBytes?: number | null;
  sourcePath?: string | null;
}

export interface SiteGrabResult {
  pageUrl: string;
  pageTitle: string;
  detectedEngine?: string;
  availableExts?: string[];
  items: GrabbedLinkItem[];
}

export interface GdriveAccountSummary {
  id: string;
  email: string;
  displayName: string;
  clientId: string;
  storageLimit?: number | null;
  storageUsage?: number | null;
  isActive: boolean;
  expiresAtMs: number;
  updatedAtMs: number;
}

export interface GdriveStatus {
  configured: boolean;
  signedIn: boolean;
  clientId: string;
  email: string | null;
  displayName: string | null;
  storageLimit: number | null;
  storageUsage: number | null;
  activeAccountId?: string | null;
  accounts?: GdriveAccountSummary[];
}

export interface GdriveFileItem {
  id: string;
  name: string;
  mimeType: string;
  size: number;
  md5Checksum: string | null;
  sha256Checksum: string | null;
  modifiedTime: string | null;
  isFolder: boolean;
}

export interface GdriveExpandedFile {
  id: string;
  name: string;
  subpath: string;
  size: number;
  mimeType: string;
  url: string;
}

export interface GdriveFolderExpandResult {
  folderId: string;
  folderName: string;
  files: GdriveExpandedFile[];
  usedApi: boolean;
}

export interface TorrentFileItem {
  id: number;
  name: string;
  length: number;
  downloadedBytes: number;
  included: boolean;
}

export interface TorrentProbeResult {
  infoHash: string;
  name: string;
  totalBytes: number;
  files: TorrentFileItem[];
}

export interface AddTorrentRequest {
  source: string;
  torrentBase64?: string | null;
  saveDir?: string | null;
  onlyFiles?: number[] | null;
  startImmediately?: boolean;
  seedRatioLimit?: number | null;
  extraTrackers?: string[] | null;
}

export interface BtSettings {
  uploadLimitBps: number;
  downloadLimitBps: number;
  seedRatioLimit: number;
  usePublicTrackers: boolean;
  autoCreateSubfolder?: boolean;
  customTrackers: string[];
}

export interface TorrentTaskSnapshot {
  id: number;
  infoHash: string;
  name: string;
  saveDir: string;
  state: string;
  totalBytes: number;
  downloadedBytes: number;
  uploadedBytes: number;
  downloadSpeedBps: number;
  uploadSpeedBps: number;
  etaSeconds: number | null;
  peersLive: number;
  peersSeen: number;
  seedRatio: number;
  seedRatioLimit: number;
  finished: boolean;
  error: string | null;
  files: TorrentFileItem[];
}

export interface WebDavProfile {
  id: string;
  name: string;
  baseUrl: string;
  username: string;
  password: string;
  allowInsecureTls: boolean;
}

export interface WebDavEntry {
  name: string;
  path: string;
  fullUrl: string;
  isDir: boolean;
  size: number;
  modified: string | null;
  modifiedEpochMs?: number | null;
  contentType: string | null;
}

export interface SmbProfile {
  id: string;
  name: string;
  path: string;
  username?: string;
  password?: string;
}

export interface BatchUploadResult {
  uploaded: number;
  skipped: number;
  failed: number;
  totalBytes: number;
  errors: string[];
}

export interface WebDavUploadProgress {
  uploading: boolean;
  filename: string;
  uploadedBytes: number;
  totalBytes: number;
  percent: number;
  speedBps: number;
  completedFiles?: number;
  totalFiles?: number;
  skippedFiles?: number;
  activeThreads?: number;
}

export interface UploadRecord {
  id: string;
  sourceKind: 'manual' | 'auto' | string;
  targetKind: 'webdav' | 'gdrive' | 'smb' | string;
  profileId: string;
  targetLabel: string;
  remoteDir: string;
  localPath: string;
  filename: string;
  totalBytes: number;
  uploadedBytes: number;
  status: 'uploading' | 'completed' | 'failed' | string;
  errorMessage: string | null;
  createdAtMs: number;
  completedAtMs: number | null;
  taskId: string | null;
}

export interface BrowseUploadFolderItem {
  name: string;
  path: string;
}

export interface BrowseUploadTargetResult {
  ok: boolean;
  key: string;
  kind: string;
  currentPath: string;
  currentLabel: string;
  parentPath: string | null;
  canGoUp: boolean;
  folders: BrowseUploadFolderItem[];
}

export type RemoteTargetKind = 'gdrive' | 'webdav' | 'local' | 'smb';
export type RemoteSortField = 'name' | 'modifiedTime' | 'size' | 'ext';
export type RemoteSortDir = 'asc' | 'desc';
export type RemoteSearchScope = 'currentDir' | 'recursive' | 'global';
export type RemoteMatchMode = 'contains' | 'exact' | 'wildcard' | 'regex';

export interface GoogleDocExportOption {
  format: string;
  mimeType: string;
  label: string;
}

export interface RemoteBrowseQuery {
  targetKind: RemoteTargetKind;
  profileId?: string | null;
  folderIdOrPath: string;
  sortBy?: RemoteSortField;
  sortDir?: RemoteSortDir;
  foldersFirst?: boolean;
  searchQuery?: string | null;
  searchScope?: RemoteSearchScope;
  matchMode?: RemoteMatchMode;
  extFilters?: string[];
  onlyFolders?: boolean;
  minSizeBytes?: number | null;
  maxSizeBytes?: number | null;
  modifiedAfterMs?: number | null;
  modifiedBeforeMs?: number | null;
  pageToken?: string | null;
  pageSize?: number | null;
  forceRefresh?: boolean;
}

export interface RemoteBrowseItem {
  id: string;
  name: string;
  path: string;
  ext: string;
  isFolder: boolean;
  size: number;
  mimeType?: string | null;
  modifiedTime?: string | null;
  modifiedEpochMs?: number | null;
  md5Checksum?: string | null;
  sha256Checksum?: string | null;
  isGoogleDoc?: boolean;
  exportFormats?: GoogleDocExportOption[];
  fullUrl?: string | null;
}

export interface RemoteBrowseResult {
  targetKind: RemoteTargetKind;
  currentPath: string;
  currentLabel: string;
  parentPath?: string | null;
  canGoUp: boolean;
  items: RemoteBrowseItem[];
  totalMatched: number;
  nextPageToken?: string | null;
  hasMore: boolean;
  fromCache: boolean;
  cachedAtMs?: number | null;
  truncated?: boolean;
}

export interface SiteProfile {
  id: string;
  name: string;
  domainPattern: string;
  headers: Record<string, string>;
  cookie: string;
  userAgent: string;
  referer: string;
  maxConnections?: number | null;
  enabled: boolean;
  updatedAtMs: number;
}

export interface ParsedCommandRequest {
  kind: 'curl' | 'powershell' | string;
  url: string;
  method: string;
  headers: Record<string, string>;
  cookie?: string | null;
  referer?: string | null;
  userAgent?: string | null;
  filename?: string | null;
  insecureTls: boolean;
}

export interface CloudExplorerTarget {
  key: string;
  targetKind: RemoteTargetKind;
  profileId: string;
  label: string;
  sublabel: string;
  defaultPath: string;
  connected: boolean;
  isActive?: boolean;
}

export interface CloudTransferEndpoint {
  kind: 'gdrive' | 'webdav' | 'http' | string;
  profileId?: string | null;
  pathOrId: string;
  filename?: string | null;
  headers?: Record<string, string>;
  exportFormat?: string | null;
}

export interface CloudTransferRequest {
  source: CloudTransferEndpoint;
  destination: CloudTransferEndpoint;
  overwrite?: boolean;
}

export interface CloudTransferProgress {
  id: string;
  filename: string;
  sourceKind: string;
  sourceLabel: string;
  destKind: string;
  destLabel: string;
  destPath: string;
  transferredBytes: number;
  totalBytes?: number | null;
  percent: number;
  speedBps: number;
  status: 'queued' | 'transferring' | 'completed' | 'failed' | 'cancelled' | string;
  errorMessage?: string | null;
  createdAtMs: number;
  completedAtMs?: number | null;
}

export type ArchiveSecuritySeverity = 'info' | 'warning' | 'critical';

export interface ArchiveSecurityWarning {
  code: string;
  severity: ArchiveSecuritySeverity;
  entryPath: string;
  message: string;
}

export interface ArchiveEntryItem {
  path: string;
  name: string;
  isDir: boolean;
  uncompressedSize: number;
  compressedSize: number;
  crc32?: string | null;
  modified?: string | null;
  encrypted: boolean;
  warnings?: string[];
}

export interface ArchivePreviewResult {
  source: string;
  archiveType: 'zip' | 'tar' | 'tar.gz' | '7z' | string;
  previewMode: 'remote_range_eocd' | 'local_file' | string;
  totalArchiveBytes?: number | null;
  totalEntries: number;
  totalUncompressedBytes: number;
  truncated: boolean;
  entries: ArchiveEntryItem[];
  warnings: ArchiveSecurityWarning[];
  riskLevel: 'safe' | 'caution' | 'danger' | string;
}

export type DohProvider = 'cloudflare' | 'google' | 'custom';

export interface ProxyRule {
  id: string;
  name: string;
  enabled: boolean;
  domainPattern: string;
  proxyUrl: string;
  note?: string;
}

export interface MirrorCandidateInfo {
  url: string;
  domain: string;
  reachable: boolean;
  supportsRange: boolean;
  totalBytes?: number | null;
  etag?: string | null;
  matchesPrimary: boolean;
  latencyMs: number;
  error?: string | null;
}

export interface MirrorProbeResult {
  primary: ProbeResult;
  mirrors: MirrorCandidateInfo[];
}

export type AiProviderKind = 'openai' | 'gemini' | 'claude' | 'ollama' | 'custom';

export interface AiProviderConfig {
  id: string;
  name: string;
  provider: AiProviderKind;
  baseUrl: string;
  apiKey: string;
  model: string;
  enabled: boolean;
  isActive: boolean;
  redactSecrets: boolean;
  updatedAtMs: number;
}

export interface AiSuggestedFix {
  action:
    | 'set_max_connections'
    | 'enable_gradual_ramp_up'
    | 'set_proxy'
    | 'update_headers'
    | 'enable_insecure_tls'
    | 'retry_task'
    | string;
  label: string;
  description: string;
  maxConnections?: number | null;
  proxyOverride?: string | null;
  headers?: Record<string, string>;
}

export interface AiDiagnosisResult {
  taskId: string;
  usedAi: boolean;
  summary: string;
  rootCause: string;
  redactedLogPreview: string;
  suggestedFixes: AiSuggestedFix[];
}

export interface AiCommandAction {
  action:
    | 'pause_all'
    | 'resume_all'
    | 'retry_failed'
    | 'set_global_speed_limit'
    | 'set_failed_max_connections'
    | 'filter_tasks'
    | 'open_modal'
    | 'add_task'
    | 'clean_filename'
    | string;
  summary: string;
  speedLimitBps?: number | null;
  maxConnections?: number | null;
  filterStatus?: string | null;
  searchQuery?: string | null;
  modalName?: string | null;
  url?: string | null;
  executed: boolean;
}

export interface CleanedFilenameResult {
  originalFilename: string;
  suggestedFilename: string;
  suggestedCategory: Category;
  usedAi: boolean;
  reason: string;
}

export interface AiConnectionTestResult {
  ok: boolean;
  latencyMs: number;
  message: string;
}

export interface ModelHubFileItem {
  name: string;
  path: string;
  ext: string;
  size: number;
  downloadUrl: string;
  sha256?: string | null;
  isModelWeight?: boolean;
  quantTag?: string | null;
}

export interface ModelHubInspectResult {
  provider: 'github' | 'huggingface' | string;
  repoId: string;
  revisionOrTag: string;
  title: string;
  sourceUrl: string;
  notes: string;
  files: ModelHubFileItem[];
}

export interface ModelHubEnqueueRequest {
  items: ModelHubFileItem[];
  saveDir?: string | null;
  maxConnections?: number | null;
  proxyOverride?: string | null;
  startImmediately: boolean;
}

// v0.8.0: #05 Cloud Watch Folder
export interface CloudWatchRule {
  id: string;
  name: string;
  enabled: boolean;
  targetKind: 'gdrive' | 'webdav';
  profileId: string;
  folderIdOrPath: string;
  saveDir: string;
  includeGlobs: string;
  excludeGlobs: string;
  pollIntervalSecs: number;
  maxConnections?: number | null;
  recursive: boolean;
  lastSyncMs?: number | null;
  lastStatus: 'idle' | 'ok' | 'error' | string;
  lastError?: string | null;
  createdAtMs: number;
  updatedAtMs: number;
}

export interface CloudWatchSyncReport {
  ruleId: string;
  ruleName: string;
  scannedCount: number;
  matchedCount: number;
  enqueuedCount: number;
  skippedCount: number;
  errors: string[];
  syncedAtMs: number;
}

// v0.8.0: #17 Telegram Bot + LAN Mobile Web Remote
export interface TelegramBotConfig {
  enabled: boolean;
  botToken: string;
  hasToken: boolean;
  allowedChatIds: number[];
  notifyOnComplete: boolean;
}

export interface TelegramBotStatus {
  enabled: boolean;
  running: boolean;
  botUsername?: string | null;
  lastPollMs?: number | null;
  lastError?: string | null;
  handledCommands: number;
  rejectedUnauthorized: number;
}

export interface LanRemoteStatus {
  enabled: boolean;
  listenAddr: string;
  port: number;
  lanIp: string;
  remoteUrl: string;
  pairingToken: string;
  tokenExpiresAtMs: number;
  activeSessions: number;
}

// v0.8.0: #19 Encrypted Cross-Machine Config & Queue Sync
export interface CloudSyncTargetConfig {
  enabled: boolean;
  targetKind: 'gdrive_appdata' | 'webdav' | string;
  profileId: string;
  remotePath: string;
  autoSync: boolean;
  lastSyncMs?: number | null;
  lastRevision: number;
  lastDirection: 'push' | 'pull' | string;
  lastError?: string | null;
}

export interface CloudSyncResult {
  direction: 'push' | 'pull' | string;
  targetKind: string;
  revision: number;
  syncedAtMs: number;
  importedRouteRules: number;
  importedProxyRules: number;
  importedWatchRules: number;
  importedQueuedTasks: number;
  message: string;
}

// v0.8.0: #16 Built-in MCP Server
export interface McpClientConfigInfo {
  command: string;
  args: string[];
  bridgePort: number;
  bridgeUrl: string;
  claudeDesktopJson: string;
  cursorJson: string;
  antigravityJson: string;
  tools: string[];
}
