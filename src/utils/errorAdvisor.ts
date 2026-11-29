import type { DownloadTask } from '../ipc/types';

export type ErrorAdviceAction = 'refresh-url' | 'open-webdav' | 'open-settings' | 'retry';

export interface ErrorAdvice {
  hint: string;
  actionLabel: string;
  actionType: ErrorAdviceAction;
}

export function diagnoseTaskError(task: DownloadTask): ErrorAdvice | null {
  if (task.status !== 'error' || !task.errorMessage) {
    return null;
  }
  const msg = task.errorMessage.toLowerCase();

  if (
    msg.includes('401') ||
    msg.includes('unauthorized') ||
    msg.includes('webdav') ||
    msg.includes('認證')
  ) {
    return {
      hint: '伺服器驗證失敗或密碼已變更，請檢查 WebDAV 帳密或重新授權。',
      actionLabel: '檢查 WebDAV 認證',
      actionType: 'open-webdav',
    };
  }

  if (
    msg.includes('403') ||
    msg.includes('410') ||
    msg.includes('404') ||
    msg.includes('expired') ||
    msg.includes('forbidden') ||
    msg.includes('signature') ||
    msg.includes('token')
  ) {
    return {
      hint: '下載網址可能已過期或權杖失效，可保留已下載進度並替換新連結。',
      actionLabel: '更新連結並續傳',
      actionType: 'refresh-url',
    };
  }

  if (
    msg.includes('yt-dlp') ||
    msg.includes('ffmpeg') ||
    msg.includes('unsupported url') ||
    msg.includes('private video') ||
    msg.includes('sign in') ||
    msg.includes('extractor')
  ) {
    return {
      hint: '影音平台解析核心可能需要更新，建議前往設定更新 yt-dlp / ffmpeg。',
      actionLabel: '前往更新影音核心',
      actionType: 'open-settings',
    };
  }

  if (
    msg.includes('timeout') ||
    msg.includes('timed out') ||
    msg.includes('reset') ||
    msg.includes('eof') ||
    msg.includes('connection') ||
    msg.includes('連線')
  ) {
    return {
      hint: '網路連線暫時不穩或中斷，可直接從斷點繼續下載。',
      actionLabel: '立即重試續傳',
      actionType: 'retry',
    };
  }

  return {
    hint: '若連結已變更，可更換新下載網址並保留既有檔案區段。',
    actionLabel: '更新連結',
    actionType: 'refresh-url',
  };
}
