export type LinkRouteKind = 'bt' | 'media' | 'gdrive' | 'cloud' | 'direct';

export interface DetectedLinkSource {
  id: string;
  label: string;
  icon: string;
  color: string;
  bg: string;
  route: LinkRouteKind;
  hint: string;
}

function matchDomain(host: string, domain: string): boolean {
  return host === domain || host.endsWith(`.${domain}`);
}

/**
 * Automatically identifies the download source / platform from any pasted URL,
 * magnet link, 40-char BT InfoHash, or cloud share link.
 */
export function detectLinkSource(raw: string): DetectedLinkSource | null {
  const s = raw.trim().split(/\r?\n/)[0]?.trim() || '';
  if (!s) return null;

  const lower = s.toLowerCase();

  // 1. BitTorrent / Magnet / InfoHash
  if (lower.startsWith('magnet:?')) {
    return {
      id: 'magnet',
      label: 'BT 磁力連結',
      icon: '🧲',
      color: '#bf5af2',
      bg: 'rgba(191, 90, 242, 0.16)',
      route: 'bt',
      hint: '將由內建純 Rust BT 引擎解析並支援挑檔下載',
    };
  }
  if (/^[0-9a-f]{40}$/i.test(s)) {
    return {
      id: 'infohash',
      label: 'BT InfoHash',
      icon: '🧲',
      color: '#bf5af2',
      bg: 'rgba(191, 90, 242, 0.16)',
      route: 'bt',
      hint: '偵測到 40 碼 BT 雜湊，將自動補全為磁力連結',
    };
  }
  if (/\.torrent(\?|$)/i.test(s)) {
    return {
      id: 'torrent',
      label: 'BT 種子檔 (.torrent)',
      icon: '🧲',
      color: '#bf5af2',
      bg: 'rgba(191, 90, 242, 0.16)',
      route: 'bt',
      hint: '建議由 BT 引擎開啟以支援挑檔與做種控制',
    };
  }

  if (!lower.startsWith('http://') && !lower.startsWith('https://')) {
    return null;
  }

  let host = '';
  let path = '';
  try {
    const u = new URL(s);
    host = u.hostname.toLowerCase();
    path = u.pathname.toLowerCase();
  } catch {
    return null;
  }

  // 2. Video / Streaming platforms
  if (matchDomain(host, 'youtube.com') || host === 'youtu.be') {
    return {
      id: 'youtube',
      label: 'YouTube 影音',
      icon: '▶️',
      color: '#ff3b30',
      bg: 'rgba(255, 59, 48, 0.14)',
      route: 'media',
      hint: '支援 4K/1080p MP4、純音訊 MP3/M4A 與多語系字幕',
    };
  }
  if (matchDomain(host, 'bilibili.com') || host === 'b23.tv') {
    return {
      id: 'bilibili',
      label: 'Bilibili (B站)',
      icon: '📺',
      color: '#00a1d6',
      bg: 'rgba(0, 161, 214, 0.15)',
      route: 'media',
      hint: '建議切換影音解析取得高畫質與音訊',
    };
  }
  if (matchDomain(host, 'tiktok.com') || matchDomain(host, 'douyin.com')) {
    return {
      id: 'tiktok',
      label: 'TikTok / 抖音',
      icon: '🎵',
      color: '#ff2d55',
      bg: 'rgba(255, 45, 85, 0.15)',
      route: 'media',
      hint: '支援無浮水印影音解析下載',
    };
  }
  if (
    matchDomain(host, 'instagram.com') ||
    matchDomain(host, 'x.com') ||
    matchDomain(host, 'twitter.com') ||
    matchDomain(host, 'facebook.com') ||
    matchDomain(host, 'fb.watch') ||
    matchDomain(host, 'twitch.tv') ||
    matchDomain(host, 'vimeo.com')
  ) {
    const platformName = matchDomain(host, 'instagram.com')
      ? 'Instagram'
      : matchDomain(host, 'twitch.tv')
        ? 'Twitch'
        : matchDomain(host, 'vimeo.com')
          ? 'Vimeo'
          : matchDomain(host, 'facebook.com') || matchDomain(host, 'fb.watch')
            ? 'Facebook'
            : 'X (Twitter)';
    return {
      id: 'social-media',
      label: `${platformName} 影音`,
      icon: '🎬',
      color: '#ff9f0a',
      bg: 'rgba(255, 159, 10, 0.16)',
      route: 'media',
      hint: '建議切換影音解析以擷取最高畫質串流',
    };
  }
  if (/\.(m3u8|mpd)(\?|$)/i.test(s)) {
    return {
      id: 'hls',
      label: 'HLS / DASH 串流',
      icon: '📡',
      color: '#ff9f0a',
      bg: 'rgba(255, 159, 10, 0.16)',
      route: 'media',
      hint: '串流切片清單，將自動合併為完整 MP4',
    };
  }

  // 3. Cloud Drives & Storage Services
  if (matchDomain(host, 'drive.google.com') || matchDomain(host, 'docs.google.com')) {
    return {
      id: 'gdrive',
      label: 'Google Drive 雲端',
      icon: '☁️',
      color: '#34c759',
      bg: 'rgba(52, 199, 89, 0.15)',
      route: 'gdrive',
      hint: '若已登入 Google 帳號將自動走官方 API 多線程加速與 SHA-256 校驗',
    };
  }
  if (matchDomain(host, 'mega.nz') || matchDomain(host, 'mega.co.nz')) {
    return {
      id: 'mega',
      label: 'MEGA 雲端空間',
      icon: '🔴',
      color: '#d9272e',
      bg: 'rgba(217, 39, 46, 0.15)',
      route: 'cloud',
      hint: '偵測到 MEGA 分享連結（若為加密頁面建議透過瀏覽器接管實際直連）',
    };
  }
  if (
    matchDomain(host, '1drv.ms') ||
    matchDomain(host, 'onedrive.live.com') ||
    matchDomain(host, 'sharepoint.com')
  ) {
    return {
      id: 'onedrive',
      label: 'OneDrive 雲端',
      icon: '☁️',
      color: '#0078d4',
      bg: 'rgba(0, 120, 212, 0.15)',
      route: 'cloud',
      hint: 'OneDrive / SharePoint 載點，支援多線程續傳',
    };
  }
  if (matchDomain(host, 'dropbox.com') || matchDomain(host, 'dropboxusercontent.com')) {
    return {
      id: 'dropbox',
      label: 'Dropbox 雲端',
      icon: '📦',
      color: '#0061ff',
      bg: 'rgba(0, 97, 255, 0.15)',
      route: 'cloud',
      hint: 'Dropbox 雲端分享連結（建議直連參數 dl=1）',
    };
  }
  if (
    matchDomain(host, 'mediafire.com') ||
    matchDomain(host, 'pixeldrain.com') ||
    matchDomain(host, 'gofile.io') ||
    matchDomain(host, '1fichier.com')
  ) {
    const label = matchDomain(host, 'mediafire.com')
      ? 'MediaFire'
      : matchDomain(host, 'pixeldrain.com')
        ? 'Pixeldrain'
        : matchDomain(host, 'gofile.io')
          ? 'Gofile'
          : '1Fichier';
    return {
      id: 'filehost',
      label: `${label} 網盤`,
      icon: '🌐',
      color: '#5ac8fa',
      bg: 'rgba(90, 200, 250, 0.16)',
      route: 'cloud',
      hint: '免費空間網盤，已啟用 429 防封鎖降檔保護',
    };
  }

  // 4. Developer / AI Models / NAS / OpenList
  if (matchDomain(host, 'github.com') || matchDomain(host, 'githubusercontent.com')) {
    return {
      id: 'github',
      label: 'GitHub 專案載點',
      icon: '🐙',
      color: '#8e8e93',
      bg: 'rgba(142, 142, 147, 0.18)',
      route: 'direct',
      hint: '支援多線程高速抓取 Release 資產與原始檔',
    };
  }
  if (matchDomain(host, 'huggingface.co')) {
    return {
      id: 'huggingface',
      label: 'HuggingFace 模型',
      icon: '🤗',
      color: '#ffb000',
      bg: 'rgba(255, 176, 0, 0.16)',
      route: 'direct',
      hint: 'AI 權重／大型模型檔，將自動啟用多線程與斷點續傳',
    };
  }
  if (host.includes('openlist') || host.includes('alist') || path.startsWith('/d/') || s.includes(':5244')) {
    return {
      id: 'openlist',
      label: 'OpenList / NAS 直連',
      icon: '🖥️',
      color: '#30d158',
      bg: 'rgba(48, 209, 88, 0.16)',
      route: 'direct',
      hint: '自架網盤／NAS 高速直連，支援多線程加速',
    };
  }

  // 5. Generic direct HTTP(S) file
  return {
    id: 'direct',
    label: `HTTP 直連 (${host})`,
    icon: '⚡',
    color: '#0a84ff',
    bg: 'rgba(10, 132, 255, 0.14)',
    route: 'direct',
    hint: '支援 1～64 線程動態切分與 NTFS 零合併落盤',
  };
}
