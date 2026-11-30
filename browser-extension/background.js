const BRIDGE_BASE = 'http://127.0.0.1:17890';
const BRIDGE_INTERCEPT_URL = `${BRIDGE_BASE}/api/v1/intercept`;
const BRIDGE_MEDIA_URL = `${BRIDGE_BASE}/api/v1/media/intercept`;
const BRIDGE_MEDIA_TASK_URL = `${BRIDGE_BASE}/api/v1/media/tasks`;
const BRIDGE_MODEL_HUB_HANDOFF_URL = `${BRIDGE_BASE}/api/v1/model-hub/handoff`;
const BRIDGE_TARGETS_URL = `${BRIDGE_BASE}/api/v1/targets`;
const BRIDGE_TARGETS_BROWSE_URL = `${BRIDGE_BASE}/api/v1/targets/browse`;
const NATIVE_HOST_NAME = 'com.fluxget.bridge';

const DEFAULT_EXTS = [
  'zip', '7z', 'rar', 'tar', 'gz', 'xz',
  'exe', 'msi', 'msix', 'iso', 'img', 'vhd', 'vhdx',
  'mp4', 'mkv', 'webm', 'mov', 'avi', 'flac', 'mp3',
  'pdf', 'apk'
];

const VIDEO_PLATFORM_HOSTS = [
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

const MIN_AUTO_INTERCEPT_BYTES = 2 * 1024 * 1024;
const MIN_MEDIA_SNIFF_BYTES = 256 * 1024;
const MAX_MEDIA_PER_TAB = 30;

// tabId -> Array<{ url, kind, ext, sizeBytes, contentType, ts }>
const tabMediaMap = new Map();

// MV3 service workers sleep after ~30s idle; persist sniffed media into session storage.
const SESSION_KEY = 'fluxgetTabMedia';
const restoreReady = (async () => {
  try {
    const stored = await chrome.storage.session.get(SESSION_KEY);
    const obj = stored?.[SESSION_KEY] || {};
    for (const [tabId, list] of Object.entries(obj)) {
      if (Array.isArray(list) && !tabMediaMap.has(Number(tabId))) {
        tabMediaMap.set(Number(tabId), list);
      }
    }
  } catch {
    // session storage unavailable
  }
})();

let persistTimer = null;
function schedulePersist() {
  if (persistTimer) return;
  persistTimer = setTimeout(() => {
    persistTimer = null;
    const obj = {};
    for (const [tabId, list] of tabMediaMap.entries()) {
      obj[tabId] = list;
    }
    chrome.storage.session.set({ [SESSION_KEY]: obj }).catch(() => {});
  }, 400);
}

function isSupportedVideoPlatform(rawUrl) {
  try {
    const host = new URL(rawUrl).hostname.toLowerCase();
    return VIDEO_PLATFORM_HOSTS.some((d) => host === d || host.endsWith(`.${d}`));
  } catch {
    return false;
  }
}

function detectModelHubUrl(rawUrl) {
  try {
    const u = new URL(rawUrl);
    const host = u.hostname.toLowerCase();
    const parts = u.pathname.split('/').filter(Boolean);
    if (host === 'huggingface.co' || host === 'hf.co') {
      const reserved = new Set([
        'models', 'datasets', 'spaces', 'docs', 'pricing', 'login',
        'join', 'settings', 'organizations', 'enterprise', 'blog', 'papers',
      ]);
      if (parts[0] === 'datasets' && parts.length >= 3) {
        return { provider: 'huggingface', label: 'HuggingFace 資料集', url: rawUrl };
      }
      if (parts.length >= 2 && !reserved.has(parts[0].toLowerCase())) {
        return { provider: 'huggingface', label: 'HuggingFace 模型庫', url: rawUrl };
      }
    }
    if (host === 'github.com' && parts.length >= 3 && parts[2].toLowerCase() === 'releases') {
      return { provider: 'github', label: 'GitHub Releases', url: rawUrl };
    }
  } catch {
    // ignore
  }
  return null;
}

function getHeader(headers, name) {
  if (!headers) return '';
  const target = name.toLowerCase();
  const found = headers.find((h) => h.name && h.name.toLowerCase() === target);
  return found ? (found.value || '') : '';
}

function updateTabBadge(tabId) {
  if (tabId < 0) return;
  const list = tabMediaMap.get(tabId) || [];
  const text = list.length > 0 ? String(list.length) : '';
  chrome.action.setBadgeText({ tabId, text }).catch(() => {});
  if (text) {
    chrome.action.setBadgeBackgroundColor({ tabId, color: '#0ea5e9' }).catch(() => {});
  }
}

chrome.runtime.onInstalled.addListener(() => {
  chrome.storage.local.get(
    ['enabled', 'floatingBtnEnabled', 'minSizeMb', 'defaultThreads', 'mutedHosts'],
    (existing) => {
      chrome.storage.local.set({
        enabled: existing.enabled !== false,
        floatingBtnEnabled: existing.floatingBtnEnabled !== false,
        minSizeMb: existing.minSizeMb ?? 2,
        defaultThreads: existing.defaultThreads ?? 16,
        mutedHosts: Array.isArray(existing.mutedHosts) ? existing.mutedHosts : [],
      });
    },
  );

  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({
      id: 'fluxget-download-link',
      title: '使用 FluxGet 多線程極速下載此連結',
      contexts: ['link', 'video', 'audio'],
    });
    chrome.contextMenus.create({
      id: 'fluxget-parse-media',
      title: '使用 FluxGet 解析下載此頁影音 (YouTube / 串流)',
      contexts: ['page', 'link', 'video', 'audio'],
    });
    chrome.contextMenus.create({
      id: 'fluxget-model-hub',
      title: '🤖 送入 FluxGet Model Hub (GitHub Releases / HuggingFace)',
      contexts: ['page', 'link'],
    });
  });
});

chrome.tabs.onRemoved.addListener((tabId) => {
  tabMediaMap.delete(tabId);
  schedulePersist();
});

chrome.tabs.onUpdated.addListener((tabId, changeInfo) => {
  if (changeInfo.status === 'loading' && changeInfo.url) {
    tabMediaMap.delete(tabId);
    schedulePersist();
    updateTabBadge(tabId);
  }
});

// IDM-style webRequest media & playlist sniffer
chrome.webRequest.onHeadersReceived.addListener(
  (details) => {
    if (details.tabId < 0 || !details.url || !details.url.startsWith('http')) return;
    if (details.url.includes('127.0.0.1:17890')) return;
    // Skip raw encrypted YouTube videoplayback chunks (handled via yt-dlp page URL instead)
    if (details.url.includes('googlevideo.com/videoplayback')) return;

    const cleanUrl = details.url.split('?')[0].toLowerCase();
    const ct = getHeader(details.responseHeaders, 'content-type').split(';')[0].trim().toLowerCase();
    const clRaw = getHeader(details.responseHeaders, 'content-length');
    const sizeBytes = clRaw ? parseInt(clRaw, 10) || 0 : 0;

    const isHls =
      cleanUrl.endsWith('.m3u8') ||
      ct.includes('mpegurl') ||
      ct === 'application/x-mpegurl' ||
      ct === 'application/vnd.apple.mpegurl';
    const isDash = cleanUrl.endsWith('.mpd') || ct === 'application/dash+xml';
    const isMediaExt = /\.(mp4|webm|mkv|mov|flv|m4a|mp3|aac)$/i.test(cleanUrl);
    const isMediaMime = ct.startsWith('video/') || ct.startsWith('audio/');

    if (!isHls && !isDash && !isMediaExt && !isMediaMime) return;
    if (!isHls && !isDash && sizeBytes > 0 && sizeBytes < MIN_MEDIA_SNIFF_BYTES) return;
    if (!isHls && !isDash && cleanUrl.endsWith('.ts')) return; // avoid noisy raw TS chunks when m3u8 exists

    let kind = 'media';
    let ext = 'mp4';
    if (isHls) {
      kind = 'HLS 串流 (m3u8)';
      ext = 'm3u8';
    } else if (isDash) {
      kind = 'DASH 串流 (mpd)';
      ext = 'mpd';
    } else if (ct.startsWith('audio/') || /\.(mp3|m4a|aac|flac)$/i.test(cleanUrl)) {
      kind = '音訊流';
      ext = cleanUrl.split('.').pop() || 'm4a';
    } else {
      kind = '視訊流';
      ext = cleanUrl.split('.').pop() || 'mp4';
    }

    const list = tabMediaMap.get(details.tabId) || [];
    if (list.some((item) => item.url === details.url)) return;

    list.unshift({
      url: details.url,
      kind,
      ext,
      sizeBytes,
      contentType: ct || 'video/mp4',
      ts: Date.now(),
    });
    if (list.length > MAX_MEDIA_PER_TAB) {
      list.length = MAX_MEDIA_PER_TAB;
    }
    tabMediaMap.set(details.tabId, list);
    schedulePersist();
    updateTabBadge(details.tabId);
  },
  { urls: ['<all_urls>'], types: ['xmlhttprequest', 'media', 'other'] },
  ['responseHeaders'],
);

async function collectAuthHeaders(targetUrl, pageUrl) {
  const headers = {
    'User-Agent': navigator.userAgent,
  };
  if (pageUrl) {
    headers['Referer'] = pageUrl;
  }
  const cookieMap = new Map();
  for (const u of [targetUrl, pageUrl]) {
    if (!u || !u.startsWith('http')) continue;
    try {
      const cookies = await chrome.cookies.getAll({ url: u });
      for (const c of cookies || []) {
        cookieMap.set(c.name, c.value);
      }
    } catch {
      // ignore restricted scheme
    }
  }
  if (cookieMap.size > 0) {
    headers['Cookie'] = Array.from(cookieMap.entries())
      .map(([k, v]) => `${k}=${v}`)
      .join('; ');
  }
  return headers;
}

async function dispatchDirectToFluxGet(payload) {
  try {
    const resp = await fetch(BRIDGE_INTERCEPT_URL, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
    if (resp.ok) return true;
  } catch {
    // fallback to Native Messaging
  }
  try {
    const reply = await chrome.runtime.sendNativeMessage(NATIVE_HOST_NAME, payload);
    return Boolean(reply && reply.accepted);
  } catch {
    return false;
  }
}

async function dispatchMediaPickerToFluxGet(payload) {
  try {
    const resp = await fetch(BRIDGE_MEDIA_URL, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
    if (resp.ok) return true;
  } catch {
    // fallback to Native Messaging with action: 'media_intercept'
  }
  try {
    const reply = await chrome.runtime.sendNativeMessage(NATIVE_HOST_NAME, {
      action: 'media_intercept',
      ...payload,
    });
    return Boolean(reply && reply.accepted);
  } catch {
    return false;
  }
}

async function dispatchMediaTaskDirectToFluxGet(payload) {
  try {
    const resp = await fetch(BRIDGE_MEDIA_TASK_URL, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
    if (resp.ok) return true;
  } catch {
    // bridge unavailable
  }
  return false;
}

async function dispatchModelHubHandoffToFluxGet(payload) {
  try {
    const resp = await fetch(BRIDGE_MODEL_HUB_HANDOFF_URL, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
    if (resp.ok) return true;
  } catch {
    // fallback to Native Messaging
  }
  try {
    const reply = await chrome.runtime.sendNativeMessage(NATIVE_HOST_NAME, {
      action: 'model_hub_handoff',
      ...payload,
    });
    return Boolean(reply && (reply.accepted || reply.ok));
  } catch {
    return false;
  }
}

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  const pageUrl = tab?.url || info.pageUrl || '';
  if (info.menuItemId === 'fluxget-model-hub') {
    const targetUrl = info.linkUrl || pageUrl;
    if (!targetUrl || !targetUrl.startsWith('http')) return;
    await dispatchModelHubHandoffToFluxGet({
      url: targetUrl,
      title: tab?.title || '',
    });
    return;
  }
  if (info.menuItemId === 'fluxget-parse-media') {
    const targetUrl = info.linkUrl || info.srcUrl || pageUrl;
    if (!targetUrl || !targetUrl.startsWith('http')) return;
    const headers = await collectAuthHeaders(targetUrl, pageUrl);
    await dispatchMediaPickerToFluxGet({
      url: targetUrl,
      pageUrl,
      title: tab?.title || '',
      headers,
      isDirectStream: false,
      mediaType: isSupportedVideoPlatform(targetUrl) ? 'platform' : 'stream',
    });
    return;
  }

  if (info.menuItemId === 'fluxget-download-link') {
    const targetUrl = info.linkUrl || info.srcUrl;
    if (!targetUrl || !targetUrl.startsWith('http')) return;
    const cfg = await chrome.storage.local.get(['defaultThreads']);
    const headers = await collectAuthHeaders(targetUrl, pageUrl);
    await dispatchDirectToFluxGet({
      url: targetUrl,
      maxConnections: cfg.defaultThreads || 16,
      headers,
      startImmediately: true,
    });
  }
});

chrome.runtime.onMessage.addListener((msg, sender, sendResponse) => {
  (async () => {
    if (msg?.type === 'GET_UPLOAD_TARGETS') {
      const cfg = await chrome.storage.local.get(['lastTargetDirs']);
      const lastTargetDirs = cfg.lastTargetDirs && typeof cfg.lastTargetDirs === 'object' ? cfg.lastTargetDirs : {};
      try {
        const controller = new AbortController();
        const timer = setTimeout(() => controller.abort(), 1800);
        const resp = await fetch(BRIDGE_TARGETS_URL, { signal: controller.signal });
        clearTimeout(timer);
        if (resp.ok) {
          const data = await resp.json();
          sendResponse({
            ok: true,
            defaultSaveDir: data.defaultSaveDir || '',
            targets: Array.isArray(data.targets) ? data.targets : [],
            lastTargetDirs,
          });
          return;
        }
      } catch {
        // FluxGet offline
      }
      sendResponse({ ok: false, targets: [], lastTargetDirs });
      return;
    }

    if (msg?.type === 'SAVE_TARGET_DIR' && msg.targetKey) {
      const cfg = await chrome.storage.local.get(['lastTargetDirs']);
      const map = cfg.lastTargetDirs && typeof cfg.lastTargetDirs === 'object' ? { ...cfg.lastTargetDirs } : {};
      map[msg.targetKey] = String(msg.dir || '');
      await chrome.storage.local.set({ lastTargetDirs: map });
      sendResponse({ ok: true });
      return;
    }

    if (msg?.type === 'BROWSE_TARGET_FOLDERS' && msg.key) {
      try {
        const controller = new AbortController();
        const timer = setTimeout(() => controller.abort(), 15000);
        const url = `${BRIDGE_TARGETS_BROWSE_URL}?key=${encodeURIComponent(String(msg.key))}&path=${encodeURIComponent(String(msg.path || ''))}`;
        const resp = await fetch(url, { signal: controller.signal });
        clearTimeout(timer);
        const data = await resp.json().catch(() => ({}));
        if (resp.ok && data?.ok) {
          sendResponse(data);
        } else {
          sendResponse({ ok: false, error: data?.error || `HTTP ${resp.status}` });
        }
      } catch (err) {
        sendResponse({ ok: false, error: err?.message || '無法讀取目標資料夾，請確認 FluxGet 主程式已開啟' });
      }
      return;
    }

    if (msg?.type === 'GET_TAB_MEDIA') {
      await restoreReady;
      const tabId = msg.tabId ?? sender.tab?.id;
      let tabUrl = msg.pageUrl || sender.tab?.url || '';
      let tabTitle = msg.pageTitle || sender.tab?.title || '';
      if ((!tabUrl || !tabTitle) && tabId >= 0) {
        try {
          const t = await chrome.tabs.get(tabId);
          tabUrl = tabUrl || t.url || '';
          tabTitle = tabTitle || t.title || '';
        } catch {
          // ignore
        }
      }
      sendResponse({
        platformMatch: isSupportedVideoPlatform(tabUrl),
        modelHub: detectModelHubUrl(tabUrl),
        pageUrl: tabUrl,
        pageTitle: tabTitle,
        items: tabId >= 0 ? tabMediaMap.get(tabId) || [] : [],
      });
      return;
    }

    if (msg?.type === 'DISPATCH_MODEL_HUB_HANDOFF') {
      const targetUrl = msg.url || sender.tab?.url || '';
      if (!targetUrl || !targetUrl.startsWith('http')) {
        sendResponse({ ok: false });
        return;
      }
      const ok = await dispatchModelHubHandoffToFluxGet({
        url: targetUrl,
        title: msg.title || sender.tab?.title || '',
      });
      sendResponse({ ok });
      return;
    }

    if (msg?.type === 'DISPATCH_MEDIA_PICKER') {
      const pageUrl = msg.pageUrl || sender.tab?.url || '';
      const targetUrl = msg.url || pageUrl;
      const lowerTarget = targetUrl.toLowerCase();
      const isYoutube =
        lowerTarget.includes('youtube.com/') ||
        lowerTarget.includes('youtu.be/') ||
        lowerTarget.includes('music.youtube.com/');
      const headers = isYoutube ? {} : await collectAuthHeaders(targetUrl, pageUrl);
      const ok = await dispatchMediaPickerToFluxGet({
        url: targetUrl,
        pageUrl,
        title: msg.title || sender.tab?.title || '',
        headers,
        isDirectStream: Boolean(msg.isDirectStream),
        mediaType: msg.mediaType || 'platform',
      });
      sendResponse({ ok });
      return;
    }

    if (msg?.type === 'DISPATCH_MEDIA_DIRECT') {
      const pageUrl = msg.pageUrl || sender.tab?.url || '';
      const targetUrl = msg.url || pageUrl;
      const lowerTarget = targetUrl.toLowerCase();
      const isYoutube =
        lowerTarget.includes('youtube.com/') ||
        lowerTarget.includes('youtu.be/') ||
        lowerTarget.includes('music.youtube.com/');
      const headers = isYoutube ? {} : await collectAuthHeaders(targetUrl, pageUrl);
      const autoUpload = msg.autoUpload
        ? { ...msg.autoUpload, deleteLocalAfterUpload: msg.autoUpload.deleteLocalAfterUpload !== false }
        : null;
      const ok = await dispatchMediaTaskDirectToFluxGet({
        url: targetUrl,
        title: msg.title || sender.tab?.title || undefined,
        saveDir: msg.saveDir || undefined,
        formatSelector: msg.formatSelector || 'bestvideo+bestaudio/best',
        audioOnly: false,
        mergeOutputFormat: 'mp4',
        embedSubtitles: false,
        headers,
        speedLimitBps: 0,
        startImmediately: true,
        autoUpload,
      });
      sendResponse({ ok });
      return;
    }

    if (msg?.type === 'DISPATCH_DIRECT_FILE') {
      const pageUrl = msg.pageUrl || sender.tab?.url || '';
      const cfg = await chrome.storage.local.get(['defaultThreads']);
      const headers = await collectAuthHeaders(msg.url, pageUrl);
      const autoUpload = msg.autoUpload
        ? { ...msg.autoUpload, deleteLocalAfterUpload: msg.autoUpload.deleteLocalAfterUpload !== false }
        : null;
      const ok = await dispatchDirectToFluxGet({
        url: msg.url,
        filename: msg.filename || undefined,
        saveDir: msg.saveDir || undefined,
        maxConnections: cfg.defaultThreads || 16,
        headers,
        startImmediately: true,
        autoUpload,
      });
      sendResponse({ ok });
      return;
    }

    sendResponse({ ok: false });
  })();
  return true;
});

const pendingFilenameIntercepts = new Map();

async function tryInterceptDownloadItem(downloadItem, fromDetermining) {
  const url = downloadItem.finalUrl || downloadItem.url;
  if (!url || (!url.startsWith('http://') && !url.startsWith('https://'))) {
    return false;
  }
  if (url.includes('127.0.0.1:17890')) {
    return false;
  }

  const cfg = await chrome.storage.local.get(['enabled', 'minSizeMb', 'defaultThreads']);
  if (cfg.enabled === false) {
    return false;
  }

  const suggestedName = downloadItem.filename
    ? downloadItem.filename.split(/[/\\]/).pop()
    : '';
  const nameLower = suggestedName.toLowerCase();
  const nameExt = nameLower.includes('.') ? nameLower.split('.').pop() : '';

  const cleanPath = url.split('?')[0].toLowerCase();
  const urlExt = cleanPath.includes('.') ? cleanPath.split('.').pop() : '';

  // If Chrome hasn't resolved the filename yet (common for Google Drive /download endpoints),
  // wait for onDeterminingFilename so we get the real Content-Disposition filename & extension.
  if (!fromDetermining && !suggestedName && !DEFAULT_EXTS.includes(urlExt)) {
    pendingFilenameIntercepts.set(downloadItem.id, Date.now());
    return false;
  }

  const minMb = Number.isFinite(cfg.minSizeMb) ? cfg.minSizeMb : 2;
  const minBytes = minMb * 1024 * 1024;

  const matchesExt = DEFAULT_EXTS.includes(nameExt) || DEFAULT_EXTS.includes(urlExt);
  const matchesSize =
    minBytes === 0
      ? downloadItem.fileSize >= 0
      : downloadItem.fileSize > 0 && downloadItem.fileSize >= minBytes;

  if (!matchesExt && !matchesSize) {
    return false;
  }

  const headers = await collectAuthHeaders(url, downloadItem.referrer || '');
  const accepted = await dispatchDirectToFluxGet({
    url,
    filename: suggestedName || undefined,
    maxConnections: cfg.defaultThreads || 16,
    headers,
    startImmediately: true,
  });

  if (accepted) {
    chrome.downloads.cancel(downloadItem.id, () => {
      chrome.downloads.erase({ id: downloadItem.id });
    });
    return true;
  }
  return false;
}

chrome.downloads.onCreated.addListener(async (downloadItem) => {
  await tryInterceptDownloadItem(downloadItem, false);
});

chrome.downloads.onDeterminingFilename.addListener((downloadItem) => {
  const wasPending = pendingFilenameIntercepts.delete(downloadItem.id);
  const hasName = Boolean(downloadItem.filename && downloadItem.filename.trim());
  if (wasPending || hasName) {
    void tryInterceptDownloadItem(downloadItem, true);
  }
});
