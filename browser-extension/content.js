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

  let enabled = true;
  let muted = false;
  let hostEl = null;
  let shadow = null;
  let pillBtn = null;
  let menuEl = null;
  let toastEl = null;
  let menuOpen = false;
  let hoverCloseTimer = null;
  let editingInputFocused = false;
  let currentVideo = null;

  function loadSettings() {
    chrome.storage.local.get(['floatingBtnEnabled', 'mutedHosts'], (cfg) => {
      enabled = cfg.floatingBtnEnabled !== false;
      const mutedList = Array.isArray(cfg.mutedHosts) ? cfg.mutedHosts : [];
      muted = mutedList.includes(location.hostname);
      evaluateVisibility();
    });
  }

  chrome.storage.onChanged.addListener(() => {
    loadSettings();
  });

  function ensureShadowUi() {
    if (hostEl) return;
    hostEl = document.createElement('div');
    hostEl.id = 'fluxget-float-host';
    shadow = hostEl.attachShadow({ mode: 'open' });

    const style = document.createElement('style');
    style.textContent = `
      .fg-wrap {
        position: fixed;
        pointer-events: auto;
        font-family: 'Segoe UI Variable', 'Microsoft JhengHei UI', system-ui, sans-serif;
        user-select: none;
      }
      .fg-pill {
        display: inline-flex;
        align-items: center;
        gap: 6px;
        padding: 6px 12px;
        border-radius: 999px;
        border: 1px solid rgba(56, 189, 248, 0.45);
        background: rgba(12, 18, 30, 0.88);
        backdrop-filter: blur(10px);
        color: #f1f5f9;
        font-size: 12px;
        font-weight: 600;
        cursor: pointer;
        box-shadow: 0 8px 22px rgba(0, 0, 0, 0.4);
        transition: transform 120ms ease, background 120ms ease, border-color 120ms ease;
      }
      .fg-pill:hover {
        background: rgba(14, 165, 233, 0.92);
        border-color: #7dd3fc;
        color: #ffffff;
        transform: translateY(-1px);
      }
      .fg-bolt {
        color: #38bdf8;
        font-size: 13px;
      }
      .fg-pill:hover .fg-bolt {
        color: #ffffff;
      }
      .fg-menu {
        margin-top: 6px;
        width: 330px;
        max-height: 75vh;
        overflow-y: auto;
        background: #0f172a;
        border: 1px solid rgba(148, 163, 184, 0.28);
        border-radius: 10px;
        box-shadow: 0 18px 42px rgba(0, 0, 0, 0.56);
        padding: 8px;
        color: #e2e8f0;
        display: none;
        flex-direction: column;
        gap: 6px;
      }
      .fg-section-label {
        font-size: 11px;
        font-weight: 600;
        color: #7dd3fc;
        padding: 4px 4px 2px;
        border-top: 1px solid rgba(148, 163, 184, 0.16);
        margin-top: 2px;
      }
      .fg-target-box {
        display: flex;
        flex-direction: column;
        gap: 6px;
        padding: 7px 8px;
        border-radius: 7px;
        border: 1px solid rgba(56, 189, 248, 0.45);
        background: rgba(15, 23, 42, 0.96);
        margin-top: 2px;
      }
      .fg-browser-bar {
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: 6px;
        padding-bottom: 4px;
        border-bottom: 1px solid rgba(148, 163, 184, 0.16);
      }
      .fg-browser-path {
        font-size: 11px;
        color: #7dd3fc;
        font-family: Consolas, monospace;
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
        flex: 1;
      }
      .fg-mini-btn {
        border: 1px solid rgba(148, 163, 184, 0.3);
        border-radius: 5px;
        padding: 2px 6px;
        background: rgba(30, 41, 59, 0.9);
        color: #e2e8f0;
        font-size: 10.5px;
        cursor: pointer;
        flex-shrink: 0;
        font-family: inherit;
      }
      .fg-mini-btn:hover:not(:disabled) {
        border-color: #38bdf8;
        background: rgba(14, 165, 233, 0.25);
      }
      .fg-mini-btn:disabled {
        opacity: 0.4;
        cursor: default;
      }
      .fg-folder-list {
        display: flex;
        flex-direction: column;
        gap: 3px;
        max-height: 150px;
        overflow-y: auto;
      }
      .fg-folder-row {
        display: flex;
        align-items: center;
        gap: 6px;
        width: 100%;
        padding: 4px 7px;
        border-radius: 5px;
        border: 1px solid rgba(148, 163, 184, 0.14);
        background: rgba(30, 41, 59, 0.65);
        color: #f1f5f9;
        font-size: 11.5px;
        cursor: pointer;
        text-align: left;
        font-family: inherit;
      }
      .fg-folder-row:hover {
        background: rgba(14, 165, 233, 0.22);
        border-color: rgba(56, 189, 248, 0.45);
      }
      .fg-target-input {
        width: 100%;
        box-sizing: border-box;
        padding: 5px 8px;
        border-radius: 6px;
        border: 1px solid rgba(148, 163, 184, 0.35);
        background: rgba(30, 41, 59, 0.9);
        color: #f8fafc;
        font-size: 11px;
        font-family: Consolas, monospace;
        outline: none;
      }
      .fg-target-input:focus {
        border-color: #38bdf8;
      }
      .fg-target-go {
        border: none;
        border-radius: 6px;
        padding: 6px 10px;
        background: #0ea5e9;
        color: #ffffff;
        font-size: 11.5px;
        font-weight: 600;
        cursor: pointer;
        font-family: inherit;
      }
      .fg-target-go:hover {
        background: #0284c7;
      }
      .fg-menu.open {
        display: flex;
      }
      .fg-menu-hdr {
        display: flex;
        justify-content: space-between;
        align-items: center;
        font-size: 11.5px;
        color: #94a3b8;
        padding: 2px 4px 4px;
        border-bottom: 1px solid rgba(148, 163, 184, 0.16);
      }
      .fg-item {
        display: flex;
        flex-direction: column;
        gap: 2px;
        padding: 7px 9px;
        border-radius: 7px;
        border: 1px solid rgba(148, 163, 184, 0.16);
        background: rgba(30, 41, 59, 0.75);
        color: #f8fafc;
        cursor: pointer;
        text-align: left;
        font-family: inherit;
      }
      .fg-item:hover {
        background: rgba(14, 165, 233, 0.22);
        border-color: rgba(56, 189, 248, 0.5);
      }
      .fg-item-primary {
        background: rgba(14, 165, 233, 0.18);
        border-color: rgba(56, 189, 248, 0.45);
      }
      .fg-item-title {
        font-size: 12px;
        font-weight: 600;
        white-space: nowrap;
        overflow: hidden;
        text-overflow: ellipsis;
      }
      .fg-item-sub {
        font-size: 11px;
        color: #94a3b8;
      }
      .fg-mute {
        border: none;
        background: transparent;
        color: #64748b;
        font-size: 11px;
        cursor: pointer;
        text-align: right;
        padding: 3px 4px;
      }
      .fg-mute:hover {
        color: #cbd5e1;
      }
      .fg-toast {
        margin-top: 6px;
        padding: 6px 10px;
        border-radius: 7px;
        background: rgba(16, 185, 129, 0.92);
        color: #ffffff;
        font-size: 11.5px;
        font-weight: 600;
        display: none;
      }
    `;

    const wrap = document.createElement('div');
    wrap.className = 'fg-wrap';

    pillBtn = document.createElement('button');
    pillBtn.type = 'button';
    pillBtn.className = 'fg-pill';
    pillBtn.innerHTML = `<span class="fg-bolt">⚡</span><span>FluxGet 下載此影片</span>`;
    pillBtn.addEventListener('click', (e) => {
      e.preventDefault();
      e.stopPropagation();
      if (menuOpen) {
        closeMenu();
      } else {
        openMenu();
      }
    });

    wrap.addEventListener('mouseenter', () => {
      if (hoverCloseTimer) {
        clearTimeout(hoverCloseTimer);
        hoverCloseTimer = null;
      }
      if (!menuOpen) {
        openMenu();
      }
    });

    wrap.addEventListener('mouseleave', () => {
      if (editingInputFocused) return;
      hoverCloseTimer = setTimeout(() => {
        if (!editingInputFocused) {
          closeMenu();
        }
      }, 280);
    });

    menuEl = document.createElement('div');
    menuEl.className = 'fg-menu';

    toastEl = document.createElement('div');
    toastEl.className = 'fg-toast';

    wrap.appendChild(pillBtn);
    wrap.appendChild(menuEl);
    wrap.appendChild(toastEl);
    shadow.appendChild(style);
    shadow.appendChild(wrap);
    document.documentElement.appendChild(hostEl);
  }

  function showToast(msg, isError = false) {
    if (!toastEl) return;
    toastEl.textContent = msg;
    toastEl.style.background = isError
      ? 'rgba(239, 68, 68, 0.94)'
      : 'rgba(16, 185, 129, 0.94)';
    toastEl.style.display = 'block';
    setTimeout(() => {
      if (toastEl) toastEl.style.display = 'none';
    }, 2800);
  }

  function closeMenu() {
    menuOpen = false;
    editingInputFocused = false;
    if (menuEl) menuEl.classList.remove('open');
  }

  function iconForTarget(t) {
    if (t.kind === 'local') return '📁';
    if (t.kind === 'smb') return '🖥️';
    if (t.kind === 'gdrive' || (t.profileId || '').startsWith('rclone-gdrive-')) return '🟢';
    return '☁️';
  }

  function composeTargetDir(t, baseDir, newSubfolder) {
    const base = String(baseDir || '').trim();
    const sub = String(newSubfolder || '').trim().replace(/^[\\/]+|[\\/]+$/g, '');
    if (!sub) return base;
    if (t.kind === 'webdav') {
      const b = base.replace(/\\+/g, '/').replace(/\/+$/, '');
      const s = sub.replace(/\\+/g, '/');
      return !b || b === '/' ? `/${s}` : `${b}/${s}`;
    }
    if (t.kind === 'gdrive') {
      const parentId = base && base !== 'root' ? base : 'root';
      return `${parentId}|${sub.replace(/\\+/g, '/')}`;
    }
    const winBase = base.replace(/[\\/]+$/, '');
    const winSub = sub.replace(/\//g, '\\');
    return winBase ? `${winBase}\\${winSub}` : winSub;
  }

  function dispatchWithTarget(target, baseDir, newSubfolder, isPlatform, items) {
    const cleanBase = String(baseDir || '').trim();
    const finalDir = composeTargetDir(target, cleanBase, newSubfolder);

    if (target.kind === 'gdrive' && finalDir === 'sharedWithMe') {
      showToast('請先點進「與我共用的項目」內的實際資料夾再開始下載', true);
      return;
    }

    if (cleanBase !== 'sharedWithMe') {
      chrome.runtime.sendMessage({
        type: 'SAVE_TARGET_DIR',
        targetKey: target.key,
        dir: cleanBase,
      });
    }

    let autoUpload = null;
    if (target.kind !== 'local') {
      autoUpload = {
        kind: target.kind,
        profileId: target.profileId || '',
        remoteDir: target.kind === 'webdav' || target.kind === 'gdrive' ? finalDir : '',
        smbPath: target.kind === 'smb' ? finalDir : '',
        deleteLocalAfterUpload: true,
      };
    }
    const saveDir = target.kind === 'local' && finalDir ? finalDir : undefined;

    closeMenu();
    if (isPlatform) {
      chrome.runtime.sendMessage(
        {
          type: 'DISPATCH_MEDIA_DIRECT',
          url: location.href,
          pageUrl: location.href,
          title: document.title,
          saveDir,
          autoUpload,
        },
        (r) => {
          showToast(
            r?.ok
              ? target.kind === 'local'
                ? `已開始下載至「${finalDir || target.label}」`
                : `已開始下載，完成後自動傳至「${target.label}」並清本機暫存`
              : '傳送失敗，請確認 FluxGet 主程式運作中',
            !r?.ok,
          );
        },
      );
      return;
    }

    const first = items[0];
    if (!first) {
      showToast('尚未偵測到串流網址，請先播放影片幾秒鐘', true);
      return;
    }
    const isPlaylist = first.ext === 'm3u8' || first.ext === 'mpd';
    chrome.runtime.sendMessage(
      {
        type: isPlaylist ? 'DISPATCH_MEDIA_DIRECT' : 'DISPATCH_DIRECT_FILE',
        url: first.url,
        pageUrl: location.href,
        title: document.title,
        saveDir,
        autoUpload,
      },
      (r) => {
        showToast(
          r?.ok
            ? target.kind === 'local'
              ? `已開始下載至「${finalDir || target.label}」`
              : `已開始下載，完成後自動傳至「${target.label}」並清本機暫存`
            : '傳送失敗，請確認 FluxGet 主程式運作中',
          !r?.ok,
        );
      },
    );
  }

  function openMenu() {
    menuOpen = true;
    menuEl.innerHTML = `<div class="fg-menu-hdr"><span>偵測影音與已連結雲端...</span><span>FluxGet</span></div>`;
    menuEl.classList.add('open');

    const mediaPromise = new Promise((resolve) => {
      chrome.runtime.sendMessage(
        {
          type: 'GET_TAB_MEDIA',
          pageUrl: location.href,
          pageTitle: document.title,
        },
        (resp) => resolve(resp || {}),
      );
    });

    const targetsPromise = new Promise((resolve) => {
      chrome.runtime.sendMessage({ type: 'GET_UPLOAD_TARGETS' }, (resp) =>
        resolve(resp || { ok: false, targets: [], lastTargetDirs: {} }),
      );
    });

    Promise.all([mediaPromise, targetsPromise]).then(([resp, targetsResp]) => {
      if (!menuEl || !menuOpen) return;
      menuEl.innerHTML = '';

      const hdr = document.createElement('div');
      hdr.className = 'fg-menu-hdr';
      const hdrLeft = document.createElement('span');
      hdrLeft.textContent = '選擇下載來源或直接傳送至雲端';
      const hdrRight = document.createElement('span');
      hdrRight.textContent = location.hostname;
      hdr.appendChild(hdrLeft);
      hdr.appendChild(hdrRight);
      menuEl.appendChild(hdr);

      const isPlatform = resp?.platformMatch || isPlatformHost(location.hostname);
      if (isPlatform) {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'fg-item fg-item-primary';
        const tSpan = document.createElement('span');
        tSpan.className = 'fg-item-title';
        tSpan.textContent = '🎬 解析此頁影片 (手動挑選 4K / 1080p / MP3)';
        const sSpan = document.createElement('span');
        sSpan.className = 'fg-item-sub';
        sSpan.textContent = document.title || location.href;
        btn.appendChild(tSpan);
        btn.appendChild(sSpan);
        btn.addEventListener('click', () => {
          closeMenu();
          chrome.runtime.sendMessage(
            {
              type: 'DISPATCH_MEDIA_PICKER',
              url: location.href,
              pageUrl: location.href,
              title: document.title,
              isDirectStream: false,
              mediaType: 'platform',
            },
            (r) => {
              showToast(
                r?.ok
                  ? '已開啟 FluxGet 畫質選擇視窗'
                  : '無法喚醒 FluxGet，請確認主程式或 Native Host 已註冊',
                !r?.ok,
              );
            },
          );
        });
        menuEl.appendChild(btn);
      }

      const items = Array.isArray(resp?.items) ? resp.items : [];
      if (items.length === 0 && currentVideo?.currentSrc && currentVideo.currentSrc.startsWith('http')) {
        items.push({
          url: currentVideo.currentSrc,
          kind: 'HTML5 影片直連',
          ext: 'mp4',
          sizeBytes: 0,
        });
      }

      for (const item of items.slice(0, 4)) {
        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'fg-item';
        const isPlaylist = item.ext === 'm3u8' || item.ext === 'mpd';
        const tSpan = document.createElement('span');
        tSpan.className = 'fg-item-title';
        tSpan.textContent = `${isPlaylist ? '📡' : '🎥'} ${item.kind} (.${item.ext})`;
        const sSpan = document.createElement('span');
        sSpan.className = 'fg-item-sub';
        sSpan.textContent = `${formatBytes(item.sizeBytes)} · ${item.url.slice(0, 46)}...`;
        btn.appendChild(tSpan);
        btn.appendChild(sSpan);
        btn.addEventListener('click', () => {
          closeMenu();
          const msgType = isPlaylist ? 'DISPATCH_MEDIA_PICKER' : 'DISPATCH_DIRECT_FILE';
          chrome.runtime.sendMessage(
            {
              type: msgType,
              url: item.url,
              pageUrl: location.href,
              title: document.title,
              isDirectStream: true,
              mediaType: item.ext,
            },
            (r) => {
              showToast(
                r?.ok
                  ? '已傳送至 FluxGet 開始下載'
                  : '無法連線 FluxGet，請確認主程式是否開啟',
                !r?.ok,
              );
            },
          );
        });
        menuEl.appendChild(btn);
      }

      const secLabel = document.createElement('div');
      secLabel.className = 'fg-section-label';
      secLabel.textContent = '🚀 快速下載並指定儲存 / 自動上傳目標：';
      menuEl.appendChild(secLabel);

      if (!targetsResp?.ok) {
        const offlineNote = document.createElement('div');
        offlineNote.className = 'fg-item-sub';
        offlineNote.style.padding = '4px 6px';
        offlineNote.style.color = '#fbbf24';
        offlineNote.textContent = '未連線至 FluxGet 主程式，啟動 FluxGet 後可載入您的雲端硬碟與 SMB 清單。';
        menuEl.appendChild(offlineNote);
      } else {
        const targets = Array.isArray(targetsResp.targets) ? targetsResp.targets : [];
        const lastDirs = targetsResp.lastTargetDirs || {};
        let expandedBox = null;

        for (const tgt of targets) {
          const tBtn = document.createElement('button');
          tBtn.type = 'button';
          tBtn.className = 'fg-item';
          const tTitle = document.createElement('span');
          tTitle.className = 'fg-item-title';
          tTitle.textContent = `${iconForTarget(tgt)} ${tgt.label}`;
          const tSub = document.createElement('span');
          tSub.className = 'fg-item-sub';
          const rawSaved = typeof lastDirs[tgt.key] === 'string' ? lastDirs[tgt.key].trim() : '';
          const initialDir = rawSaved || tgt.defaultDir || '';
          tSub.textContent = initialDir ? `上次目標：${initialDir}` : (tgt.sub || '點擊即時瀏覽雲端 / 本機資料夾');
          tBtn.appendChild(tTitle);
          tBtn.appendChild(tSub);

          const detailBox = document.createElement('div');
          detailBox.className = 'fg-target-box';
          detailBox.style.display = 'none';

          const browserBar = document.createElement('div');
          browserBar.className = 'fg-browser-bar';

          const pathLabelEl = document.createElement('span');
          pathLabelEl.className = 'fg-browser-path';
          pathLabelEl.textContent = `📂 ${initialDir || (tgt.kind === 'gdrive' ? '我的雲端硬碟' : '/')}`;

          const upBtn = document.createElement('button');
          upBtn.type = 'button';
          upBtn.className = 'fg-mini-btn';
          upBtn.textContent = '⬅ 回上層';
          upBtn.disabled = true;

          const refreshBtn = document.createElement('button');
          refreshBtn.type = 'button';
          refreshBtn.className = 'fg-mini-btn';
          refreshBtn.textContent = '🔄';
          refreshBtn.title = '重新整理此目錄';

          browserBar.appendChild(pathLabelEl);
          browserBar.appendChild(upBtn);
          browserBar.appendChild(refreshBtn);

          const folderListEl = document.createElement('div');
          folderListEl.className = 'fg-folder-list';

          const subInput = document.createElement('input');
          subInput.type = 'text';
          subInput.className = 'fg-target-input';
          subInput.value = '';
          subInput.placeholder = '選填：輸入要新建並存入的子資料夾名稱（留空＝目前資料夾）';
          subInput.addEventListener('focus', () => {
            editingInputFocused = true;
          });
          subInput.addEventListener('blur', () => {
            editingInputFocused = false;
          });

          const goBtn = document.createElement('button');
          goBtn.type = 'button';
          goBtn.className = 'fg-target-go';
          const defaultGoLabel =
            tgt.kind === 'local'
              ? '⚡ 立即下載至目前本機資料夾'
              : '☁️ 下載並只傳至此雲端（完成自動清本機）';
          goBtn.textContent = defaultGoLabel;

          let curPath = initialDir;
          let curParentPath = null;
          let navStack = [
            {
              path: tgt.defaultDir || '',
              label: tgt.kind === 'gdrive' ? '我的雲端硬碟 (根目錄)' : (tgt.defaultDir || '/'),
            },
          ];
          let loadedOnce = false;
          let reqSeq = 0;

          const updateGoBtnState = () => {
            if (tgt.kind === 'gdrive' && curPath === 'sharedWithMe' && !subInput.value.trim()) {
              goBtn.disabled = true;
              goBtn.textContent = '請先點進上方「與我共用的項目」內任一子資料夾';
            } else {
              goBtn.disabled = false;
              goBtn.textContent = defaultGoLabel;
            }
          };

          subInput.addEventListener('input', updateGoBtnState);
          subInput.addEventListener('keydown', (ev) => {
            if (ev.key === 'Enter') {
              ev.preventDefault();
              if (!goBtn.disabled) {
                dispatchWithTarget(tgt, curPath, subInput.value, isPlatform, items);
              }
            }
          });

          goBtn.addEventListener('click', (ev) => {
            ev.stopPropagation();
            if (!goBtn.disabled) {
              dispatchWithTarget(tgt, curPath, subInput.value, isPlatform, items);
            }
          });

          const loadFolders = (targetPath, pushedLabel = null, allowFallback = true) => {
            const mySeq = ++reqSeq;
            upBtn.disabled = true;
            refreshBtn.disabled = true;
            folderListEl.innerHTML = `<div class="fg-item-sub" style="padding:4px 2px;">⏳ 載入資料夾清單中...</div>`;

            chrome.runtime.sendMessage(
              { type: 'BROWSE_TARGET_FOLDERS', key: tgt.key, path: targetPath || '' },
              (res) => {
                if (mySeq !== reqSeq || !menuOpen) return;
                refreshBtn.disabled = false;

                if (!res?.ok) {
                  if (allowFallback && targetPath && targetPath !== (tgt.defaultDir || '')) {
                    navStack = [
                      {
                        path: tgt.defaultDir || '',
                        label: tgt.kind === 'gdrive' ? '我的雲端硬碟 (根目錄)' : (tgt.defaultDir || '/'),
                      },
                    ];
                    loadFolders(tgt.defaultDir || '', null, false);
                    return;
                  }
                  curPath = targetPath || '';
                  curParentPath = null;
                  folderListEl.innerHTML = '';
                  const errEl = document.createElement('div');
                  errEl.className = 'fg-item-sub';
                  errEl.style.color = '#f87171';
                  errEl.style.padding = '3px 2px';
                  errEl.textContent = `無法瀏覽：${res?.error || '連線逾時或路徑無效'}`;
                  folderListEl.appendChild(errEl);
                  updateGoBtnState();
                  return;
                }

                loadedOnce = true;
                curPath = res.currentPath ?? '';
                curParentPath = res.parentPath ?? null;

                if (pushedLabel) {
                  const last = navStack[navStack.length - 1];
                  if (!last || last.path !== curPath) {
                    navStack.push({ path: curPath, label: pushedLabel });
                  }
                } else if (curPath === (tgt.defaultDir || '')) {
                  navStack = [
                    {
                      path: tgt.defaultDir || '',
                      label: tgt.kind === 'gdrive' ? '我的雲端硬碟 (根目錄)' : (tgt.defaultDir || '/'),
                    },
                  ];
                }

                const displayLabel =
                  tgt.kind === 'gdrive'
                    ? navStack.length > 1 && navStack[navStack.length - 1].path === curPath
                      ? navStack.map((x) => x.label).join(' / ')
                      : (res.currentLabel || '我的雲端硬碟')
                    : (res.currentLabel || curPath || '/');

                pathLabelEl.textContent = `📂 ${displayLabel}`;
                pathLabelEl.title = curPath || '/';
                tSub.textContent = `目前選擇：${displayLabel}`;
                upBtn.disabled = !res.canGoUp && !(tgt.kind === 'gdrive' && navStack.length > 1);

                folderListEl.innerHTML = '';
                const folders = Array.isArray(res.folders) ? res.folders : [];
                if (folders.length === 0) {
                  const emptyHint = document.createElement('div');
                  emptyHint.className = 'fg-item-sub';
                  emptyHint.style.padding = '3px 2px';
                  emptyHint.textContent = '（此目錄無子資料夾，可直接存入此層或於下方建立新資料夾）';
                  folderListEl.appendChild(emptyHint);
                } else {
                  for (const f of folders) {
                    const rowBtn = document.createElement('button');
                    rowBtn.type = 'button';
                    rowBtn.className = 'fg-folder-row';
                    rowBtn.textContent = `📁 ${f.name}`;
                    rowBtn.title = `點此進入：${f.name}`;
                    rowBtn.addEventListener('click', (ev) => {
                      ev.stopPropagation();
                      loadFolders(f.path, f.name, false);
                    });
                    folderListEl.appendChild(rowBtn);
                  }
                }
                updateGoBtnState();
              },
            );
          };

          upBtn.addEventListener('click', (ev) => {
            ev.stopPropagation();
            if (tgt.kind === 'gdrive') {
              if (navStack.length > 1) {
                navStack.pop();
                const prev = navStack[navStack.length - 1];
                loadFolders(prev.path, null, false);
              } else {
                loadFolders('', null, false);
              }
            } else if (curParentPath !== null && curParentPath !== undefined) {
              loadFolders(curParentPath, null, false);
            }
          });

          refreshBtn.addEventListener('click', (ev) => {
            ev.stopPropagation();
            loadFolders(curPath, null, false);
          });

          detailBox.appendChild(browserBar);
          detailBox.appendChild(folderListEl);
          detailBox.appendChild(subInput);
          detailBox.appendChild(goBtn);

          tBtn.addEventListener('click', (ev) => {
            ev.stopPropagation();
            const isAlreadyOpen = detailBox.style.display === 'flex';
            if (expandedBox && expandedBox !== detailBox) {
              expandedBox.style.display = 'none';
            }
            if (isAlreadyOpen) {
              detailBox.style.display = 'none';
              expandedBox = null;
            } else {
              detailBox.style.display = 'flex';
              expandedBox = detailBox;
              if (!loadedOnce) {
                loadFolders(curPath, null, true);
              }
            }
          });

          menuEl.appendChild(tBtn);
          menuEl.appendChild(detailBox);
        }
      }

      if (!isPlatform && items.length === 0) {
        const empty = document.createElement('div');
        empty.className = 'fg-item-sub';
        empty.style.padding = '4px 6px';
        empty.textContent = '請先播放影片幾秒鐘以嗅探串流，或改用右鍵「使用 FluxGet 解析此頁影音」。';
        menuEl.appendChild(empty);
      }

      const muteBtn = document.createElement('button');
      muteBtn.type = 'button';
      muteBtn.className = 'fg-mute';
      muteBtn.textContent = `在 ${location.hostname} 隱藏懸浮下載鈕`;
      muteBtn.addEventListener('click', () => {
        chrome.storage.local.get(['mutedHosts'], (cfg) => {
          const list = Array.isArray(cfg.mutedHosts) ? cfg.mutedHosts : [];
          if (!list.includes(location.hostname)) list.push(location.hostname);
          chrome.storage.local.set({ mutedHosts: list }, () => {
            muted = true;
            closeMenu();
            evaluateVisibility();
          });
        });
      });
      menuEl.appendChild(muteBtn);

      menuEl.classList.add('open');
    });
  }

  function findLargestVideo() {
    const videos = Array.from(document.querySelectorAll('video'));
    let best = null;
    let bestArea = 0;
    for (const v of videos) {
      const rect = v.getBoundingClientRect();
      if (rect.width >= 240 && rect.height >= 160 && rect.bottom > 0 && rect.top < window.innerHeight) {
        const area = rect.width * rect.height;
        if (area > bestArea) {
          bestArea = area;
          best = { el: v, rect };
        }
      }
    }
    return best;
  }

  function evaluateVisibility() {
    if (!enabled || muted || document.fullscreenElement) {
      if (hostEl) hostEl.style.display = 'none';
      return;
    }

    const best = findLargestVideo();
    const onPlatform = isPlatformHost(location.hostname);
    if (!best && !onPlatform) {
      if (hostEl) hostEl.style.display = 'none';
      return;
    }

    ensureShadowUi();
    hostEl.style.display = 'block';
    const wrap = shadow.querySelector('.fg-wrap');
    if (best) {
      currentVideo = best.el;
      const top = Math.max(10, Math.min(window.innerHeight - 60, best.rect.top + 12));
      const right = Math.max(12, window.innerWidth - best.rect.right + 14);
      wrap.style.top = `${top}px`;
      wrap.style.right = `${right}px`;
    } else {
      currentVideo = null;
      wrap.style.top = '72px';
      wrap.style.right = '20px';
    }
  }

  document.addEventListener('click', (e) => {
    if (menuOpen && hostEl && !hostEl.contains(e.target)) {
      closeMenu();
    }
  });

  let evalPending = false;
  let lastEvalAt = 0;
  function scheduleEvaluate() {
    if (evalPending) return;
    evalPending = true;
    const wait = Math.max(0, 400 - (Date.now() - lastEvalAt));
    setTimeout(() => {
      requestAnimationFrame(() => {
        evalPending = false;
        lastEvalAt = Date.now();
        evaluateVisibility();
      });
    }, wait);
  }

  window.addEventListener('scroll', scheduleEvaluate, { passive: true });
  window.addEventListener('resize', scheduleEvaluate, { passive: true });
  document.addEventListener('fullscreenchange', scheduleEvaluate);

  const observer = new MutationObserver(() => scheduleEvaluate());
  if (document.body) {
    observer.observe(document.body, { childList: true, subtree: true });
  }
  setInterval(scheduleEvaluate, 1800);
  loadSettings();
})();
