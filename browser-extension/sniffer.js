(() => {
  if (window.top !== window) return;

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

  function isPlatformHost(host) {
    const h = (host || '').toLowerCase();
    return VIDEO_PLATFORM_HOSTS.some((d) => h === d || h.endsWith(`.${d}`));
  }

  function formatBytes(bytes) {
    if (!bytes || bytes <= 0) return '串流大小未知';
    const units = ['B', 'KB', 'MB', 'GB'];
    let val = bytes;
    let idx = 0;
    while (val >= 1024 && idx < units.length - 1) {
      val /= 1024;
      idx++;
    }
    return `${val.toFixed(1)} ${units[idx]}`;
  }

  function findLargestVideo() {
    const videos = Array.from(document.querySelectorAll('video'));
    let best = null;
    let bestArea = 0;
    for (const v of videos) {
      const rect = v.getBoundingClientRect();
      if (
        rect.width >= 240 &&
        rect.height >= 160 &&
        rect.bottom > 0 &&
        rect.top < window.innerHeight
      ) {
        const area = rect.width * rect.height;
        if (area > bestArea) {
          bestArea = area;
          best = { el: v, rect };
        }
      }
    }
    return best;
  }

  function evaluateVideoTarget(enabled, muted) {
    if (!enabled || muted || document.fullscreenElement) {
      return { visible: false, best: null, onPlatform: false };
    }
    const best = findLargestVideo();
    const onPlatform = isPlatformHost(location.hostname);
    if (!best && !onPlatform) {
      return { visible: false, best: null, onPlatform: false };
    }
    if (best) {
      const top = Math.max(10, Math.min(window.innerHeight - 60, best.rect.top + 12));
      const right = Math.max(12, window.innerWidth - best.rect.right + 14);
      return {
        visible: true,
        best,
        onPlatform,
        videoEl: best.el,
        top,
        right,
      };
    }
    return {
      visible: true,
      best: null,
      onPlatform,
      videoEl: null,
      top: 72,
      right: 20,
    };
  }

  function sendRuntimeMessage(payload, fallbackValue = null) {
    return new Promise((resolve) => {
      try {
        chrome.runtime.sendMessage(payload, (resp) => {
          if (chrome.runtime.lastError) {
            resolve(fallbackValue);
            return;
          }
          resolve(resp ?? fallbackValue);
        });
      } catch {
        resolve(fallbackValue);
      }
    });
  }

  function getTabMedia(pageUrl = location.href, pageTitle = document.title) {
    return sendRuntimeMessage(
      {
        type: 'GET_TAB_MEDIA',
        pageUrl,
        pageTitle,
      },
      {},
    );
  }

  function getUploadTargets() {
    return sendRuntimeMessage(
      { type: 'GET_UPLOAD_TARGETS' },
      { ok: false, targets: [], lastTargetDirs: {} },
    );
  }

  function saveTargetDir(targetKey, dir) {
    return sendRuntimeMessage(
      {
        type: 'SAVE_TARGET_DIR',
        targetKey,
        dir,
      },
      { ok: false },
    );
  }

  function browseTargetFolders(key, path) {
    return sendRuntimeMessage(
      {
        type: 'BROWSE_TARGET_FOLDERS',
        key,
        path: path || '',
      },
      { ok: false, error: '無法與擴充功能背景服務連線' },
    );
  }

  function dispatchMediaPicker({ url, pageUrl, title, isDirectStream, mediaType }) {
    return sendRuntimeMessage(
      {
        type: 'DISPATCH_MEDIA_PICKER',
        url,
        pageUrl,
        title,
        isDirectStream: Boolean(isDirectStream),
        mediaType: mediaType || 'platform',
      },
      { ok: false },
    );
  }

  function dispatchMediaDirect({ url, pageUrl, title, saveDir, autoUpload }) {
    return sendRuntimeMessage(
      {
        type: 'DISPATCH_MEDIA_DIRECT',
        url,
        pageUrl,
        title,
        saveDir,
        autoUpload,
      },
      { ok: false },
    );
  }

  function dispatchDirectFile({ url, pageUrl, title, saveDir, autoUpload }) {
    return sendRuntimeMessage(
      {
        type: 'DISPATCH_DIRECT_FILE',
        url,
        pageUrl,
        title,
        saveDir,
        autoUpload,
      },
      { ok: false },
    );
  }

  function muteCurrentHost(hostname = location.hostname) {
    return new Promise((resolve) => {
      chrome.storage.local.get(['mutedHosts'], (cfg) => {
        const list = Array.isArray(cfg.mutedHosts) ? cfg.mutedHosts : [];
        if (hostname && !list.includes(hostname)) {
          list.push(hostname);
        }
        chrome.storage.local.set({ mutedHosts: list }, () => resolve(list));
      });
    });
  }

  globalThis.__FluxGetSniffer = {
    VIDEO_PLATFORM_HOSTS,
    isPlatformHost,
    formatBytes,
    findLargestVideo,
    evaluateVideoTarget,
    sendRuntimeMessage,
    getTabMedia,
    getUploadTargets,
    saveTargetDir,
    browseTargetFolders,
    dispatchMediaPicker,
    dispatchMediaDirect,
    dispatchDirectFile,
    muteCurrentHost,
  };
})();
