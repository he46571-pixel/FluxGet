import type { DownloadTask, TaskStatus, TorrentTaskSnapshot } from '../ipc/types';
import { formatSpeed } from './format';

export function isBtUnifiedId(id: string): boolean {
  return id.startsWith('bt:');
}

export function parseBtUnifiedId(id: string): number | null {
  if (!id.startsWith('bt:')) return null;
  const num = Number(id.slice(3));
  return Number.isInteger(num) && num >= 0 ? num : null;
}

export function btSnapshotToDownloadTask(bt: TorrentTaskSnapshot): DownloadTask {
  let status: TaskStatus = 'paused';
  if (bt.error) {
    status = 'error';
  } else if (bt.finished) {
    status = 'completed';
  } else if (bt.state === 'live' || bt.state === 'initializing') {
    status = 'downloading';
  }

  return {
    id: `bt:${bt.id}`,
    url: `magnet:?xt=urn:btih:${bt.infoHash}`,
    finalUrl: `magnet:?xt=urn:btih:${bt.infoHash}`,
    domain: `BitTorrent · ${bt.peersLive} Peers · ↑ ${formatSpeed(bt.uploadSpeedBps)}`,
    filename: bt.name || bt.infoHash,
    saveDir: bt.saveDir,
    category: 'other',
    totalBytes: bt.totalBytes,
    downloadedBytes: bt.downloadedBytes,
    speedBps: bt.downloadSpeedBps,
    etaSeconds: bt.etaSeconds,
    status,
    supportsRange: true,
    sparseAllocated: true,
    etag: null,
    lastModified: null,
    mimeType: 'application/x-bittorrent',
    configuredMaxConnections: 16,
    effectiveMaxConnections: 16,
    activeConnections: bt.peersLive,
    forceMaxConnections: false,
    speedLimitBps: 0,
    headers: {},
    expectedSha256: null,
    computedSha256: bt.infoHash,
    sha256Verified: null,
    antiBanTriggered: false,
    antiBanNote: `做種分享率 ${bt.seedRatio.toFixed(2)}`,
    dynamicSplitsCount: 0,
    errorMessage: bt.error,
    createdAtMs: 0,
    completedAtMs: bt.finished ? Date.now() : null,
    segments: [],
    mediaOptions: null,
  };
}
