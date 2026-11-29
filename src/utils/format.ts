import type { Category, TaskStatus } from '../ipc/types';

export function formatBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || Number.isNaN(bytes)) {
    return '未知大小';
  }
  if (bytes === 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  const idx = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const val = bytes / Math.pow(1024, idx);
  return `${val >= 100 || idx === 0 ? val.toFixed(0) : val.toFixed(2)} ${units[idx]}`;
}

export function formatSpeed(bps: number): string {
  if (!bps || bps <= 0) return '0 B/s';
  return `${formatBytes(bps)}/s`;
}

export function formatEta(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds)) {
    return '—';
  }
  if (seconds <= 0) return '即將完成';
  if (seconds < 60) return `${Math.ceil(seconds)} 秒`;
  const mins = Math.floor(seconds / 60);
  const secs = Math.floor(seconds % 60);
  if (mins < 60) return `${mins} 分 ${secs.toString().padStart(2, '0')} 秒`;
  const hrs = Math.floor(mins / 60);
  const remMins = mins % 60;
  return `${hrs} 小時 ${remMins} 分`;
}

export function formatPercent(downloaded: number, total: number): string {
  if (!total || total <= 0) return downloaded > 0 ? '串流中' : '0.0%';
  const pct = Math.min(100, Math.max(0, (downloaded / total) * 100));
  return `${pct.toFixed(1)}%`;
}

export function getProgressRatio(downloaded: number, total: number): number {
  if (!total || total <= 0) return 0;
  return Math.min(1, Math.max(0, downloaded / total));
}

export function formatTimestamp(ms: number): string {
  if (!ms) return '—';
  const d = new Date(ms);
  const hh = d.getHours().toString().padStart(2, '0');
  const mm = d.getMinutes().toString().padStart(2, '0');
  const ss = d.getSeconds().toString().padStart(2, '0');
  return `${d.getMonth() + 1}/${d.getDate()} ${hh}:${mm}:${ss}`;
}

export function formatLogTime(ms: number): string {
  const d = new Date(ms);
  const hh = d.getHours().toString().padStart(2, '0');
  const mm = d.getMinutes().toString().padStart(2, '0');
  const ss = d.getSeconds().toString().padStart(2, '0');
  const mmm = d.getMilliseconds().toString().padStart(3, '0');
  return `${hh}:${mm}:${ss}.${mmm}`;
}

export function statusLabel(status: TaskStatus): string {
  switch (status) {
    case 'queued':
      return '排隊待命';
    case 'probing':
      return '探測協定中';
    case 'downloading':
      return '多線程下載中';
    case 'paused':
      return '已暫停';
    case 'verifying':
      return 'SHA-256 校驗中';
    case 'completed':
      return '已完成';
    case 'error':
      return '發生錯誤';
  }
}

export function categoryLabel(category: Category): string {
  switch (category) {
    case 'archive':
      return '壓縮檔案';
    case 'video':
      return '影音串流';
    case 'audio':
      return '音樂音訊';
    case 'application':
      return '應用程式';
    case 'diskImage':
      return '系統映像';
    case 'document':
      return '文件書籍';
    case 'other':
      return '一般檔案';
  }
}
