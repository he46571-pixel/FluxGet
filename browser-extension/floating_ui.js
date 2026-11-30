(() => {
  if (window.top !== window) return;

  const sniffer = globalThis.__FluxGetSniffer;
  if (!sniffer) return;

  let hostEl = null;
  let shadow = null;
  let pillBtn = null;
  let menuEl = null;
  let toastEl = null;
  let wrapEl = null;
  let menuOpen = false;
  let hoverCloseTimer = null;
  let editingInputFocused = false;
  let currentVideo = null;
  let onHostMuted = null;

  const SHADOW_STYLES = `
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

  function ensureShadowUi() {
    if (hostEl) return;
    hostEl = document.createElement('div');
    hostEl.id = 'fluxget-float-host';
    shadow = hostEl.attachShadow({ mode: 'open' });

    const style = document.createElement('style');
    style.textContent = SHADOW_STYLES;

    wrapEl = document.createElement('div');
    wrapEl.className = 'fg-wrap';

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

    wrapEl.addEventListener('mouseenter', () => {
      if (hoverCloseTimer) {
        clearTimeout(hoverCloseTimer);
        hoverCloseTimer = null;
      }
      if (!menuOpen) {
        openMenu();
      }
    });

    wrapEl.addEventListener('mouseleave', () => {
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

    wrapEl.appendChild(pillBtn);
    wrapEl.appendChild(menuEl);
    wrapEl.appendChild(toastEl);
    shadow.appendChild(style);
    shadow.appendChild(wrapEl);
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

  async function dispatchWithTarget(target, baseDir, newSubfolder, isPlatform, items) {
    const cleanBase = String(baseDir || '').trim();
    const finalDir = composeTargetDir(target, cleanBase, newSubfolder);

    if (target.kind === 'gdrive' && finalDir === 'sharedWithMe') {
      showToast('請先點進「與我共用的項目」內的實際資料夾再開始下載', true);
      return;
    }

    if (cleanBase !== 'sharedWithMe') {
      void sniffer.saveTargetDir(target.key, cleanBase);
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
      const r = await sniffer.dispatchMediaDirect({
        url: location.href,
        pageUrl: location.href,
        title: document.title,
        saveDir,
        autoUpload,
      });
      showToast(
        r?.ok
          ? target.kind === 'local'
            ? `已開始下載至「${finalDir || target.label}」`
            : `已開始下載，完成後自動傳至「${target.label}」並清本機暫存`
          : '傳送失敗，請確認 FluxGet 主程式運作中',
        !r?.ok,
      );
      return;
    }

    const first = items[0];
    if (!first) {
      showToast('尚未偵測到串流網址，請先播放影片幾秒鐘', true);
      return;
    }
    const isPlaylist = first.ext === 'm3u8' || first.ext === 'mpd';
    const r = isPlaylist
      ? await sniffer.dispatchMediaDirect({
          url: first.url,
          pageUrl: location.href,
          title: document.title,
          saveDir,
          autoUpload,
        })
      : await sniffer.dispatchDirectFile({
          url: first.url,
          pageUrl: location.href,
          title: document.title,
          saveDir,
          autoUpload,
        });
    showToast(
      r?.ok
        ? target.kind === 'local'
          ? `已開始下載至「${finalDir || target.label}」`
          : `已開始下載，完成後自動傳至「${target.label}」並清本機暫存`
        : '傳送失敗，請確認 FluxGet 主程式運作中',
      !r?.ok,
    );
  }

  function buildTargetRow(tgt, lastDirs, isPlatform, items, expandedState) {
    const tBtn = document.createElement('button');
    tBtn.type = 'button';
    tBtn.className = 'fg-item';
    const tTitle = document.createElement('span');
    tTitle.className = 'fg-item-title';
    tTitle.textContent = `${iconForTarget(tgt)} ${tgt.label}${tgt.isActive ? ' ★' : ''}`;
    const tSub = document.createElement('span');
    tSub.className = 'fg-item-sub';
    const rawSaved = typeof lastDirs[tgt.key] === 'string' ? lastDirs[tgt.key].trim() : '';
    const initialDir = rawSaved || tgt.defaultDir || '';
    tSub.textContent = initialDir
      ? `上次目標：${initialDir}`
      : tgt.sub || '點擊即時瀏覽雲端 / 本機資料夾';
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
        label: tgt.kind === 'gdrive' ? '我的雲端硬碟 (根目錄)' : tgt.defaultDir || '/',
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
          void dispatchWithTarget(tgt, curPath, subInput.value, isPlatform, items);
        }
      }
    });

    goBtn.addEventListener('click', (ev) => {
      ev.stopPropagation();
      if (!goBtn.disabled) {
        void dispatchWithTarget(tgt, curPath, subInput.value, isPlatform, items);
      }
    });

    const loadFolders = async (targetPath, pushedLabel = null, allowFallback = true) => {
      const mySeq = ++reqSeq;
      upBtn.disabled = true;
      refreshBtn.disabled = true;
      folderListEl.innerHTML = `<div class="fg-item-sub" style="padding:4px 2px;">⏳ 載入資料夾清單中...</div>`;

      const res = await sniffer.browseTargetFolders(tgt.key, targetPath || '');
      if (mySeq !== reqSeq || !menuOpen) return;
      refreshBtn.disabled = false;

      if (!res?.ok) {
        if (allowFallback && targetPath && targetPath !== (tgt.defaultDir || '')) {
          navStack = [
            {
              path: tgt.defaultDir || '',
              label: tgt.kind === 'gdrive' ? '我的雲端硬碟 (根目錄)' : tgt.defaultDir || '/',
            },
          ];
          void loadFolders(tgt.defaultDir || '', null, false);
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
            label: tgt.kind === 'gdrive' ? '我的雲端硬碟 (根目錄)' : tgt.defaultDir || '/',
          },
        ];
      }

      const displayLabel =
        tgt.kind === 'gdrive'
          ? navStack.length > 1 && navStack[navStack.length - 1].path === curPath
            ? navStack.map((x) => x.label).join(' / ')
            : res.currentLabel || '我的雲端硬碟'
          : res.currentLabel || curPath || '/';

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
            void loadFolders(f.path, f.name, false);
          });
          folderListEl.appendChild(rowBtn);
        }
      }
      updateGoBtnState();
    };

    upBtn.addEventListener('click', (ev) => {
      ev.stopPropagation();
      if (tgt.kind === 'gdrive') {
        if (navStack.length > 1) {
          navStack.pop();
          const prev = navStack[navStack.length - 1];
          void loadFolders(prev.path, null, false);
        } else {
          void loadFolders('', null, false);
        }
      } else if (curParentPath !== null && curParentPath !== undefined) {
        void loadFolders(curParentPath, null, false);
      }
    });

    refreshBtn.addEventListener('click', (ev) => {
      ev.stopPropagation();
      void loadFolders(curPath, null, false);
    });

    detailBox.appendChild(browserBar);
    detailBox.appendChild(folderListEl);
    detailBox.appendChild(subInput);
    detailBox.appendChild(goBtn);

    tBtn.addEventListener('click', (ev) => {
      ev.stopPropagation();
      const isAlreadyOpen = detailBox.style.display === 'flex';
      if (expandedState.box && expandedState.box !== detailBox) {
        expandedState.box.style.display = 'none';
      }
      if (isAlreadyOpen) {
        detailBox.style.display = 'none';
        expandedState.box = null;
      } else {
        detailBox.style.display = 'flex';
        expandedState.box = detailBox;
        if (!loadedOnce) {
          void loadFolders(curPath, null, true);
        }
      }
    });

    return { tBtn, detailBox };
  }

  function openMenu() {
    ensureShadowUi();
    menuOpen = true;
    menuEl.innerHTML = `<div class="fg-menu-hdr"><span>偵測影音與已連結雲端...</span><span>FluxGet</span></div>`;
    menuEl.classList.add('open');

    Promise.all([sniffer.getTabMedia(), sniffer.getUploadTargets()]).then(([resp, targetsResp]) => {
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

      const modelHub = sniffer.isModelHubPage(location.href);
      if (modelHub) {
        const mhBtn = document.createElement('button');
        mhBtn.type = 'button';
        mhBtn.className = 'fg-item fg-item-primary';
        const mhTitle = document.createElement('span');
        mhTitle.className = 'fg-item-title';
        mhTitle.textContent = `🤖 送入 FluxGet Model Hub (${modelHub.label})`;
        const mhSub = document.createElement('span');
        mhSub.className = 'fg-item-sub';
        mhSub.textContent = '批次挑選權重 / 發行檔並自動核對 SHA-256';
        mhBtn.appendChild(mhTitle);
        mhBtn.appendChild(mhSub);
        mhBtn.addEventListener('click', async () => {
          closeMenu();
          const r = await sniffer.dispatchModelHubHandoff(location.href, document.title);
          showToast(
            r?.ok
              ? '已送入 FluxGet Model Hub 解析檔案清單'
              : '無法喚醒 FluxGet，請確認主程式或 Native Host 已註冊',
            !r?.ok,
          );
        });
        menuEl.appendChild(mhBtn);
      }

      const isPlatform = resp?.platformMatch || sniffer.isPlatformHost(location.hostname);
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
        btn.addEventListener('click', async () => {
          closeMenu();
          const r = await sniffer.dispatchMediaPicker({
            url: location.href,
            pageUrl: location.href,
            title: document.title,
            isDirectStream: false,
            mediaType: 'platform',
          });
          showToast(
            r?.ok
              ? '已開啟 FluxGet 畫質選擇視窗'
              : '無法喚醒 FluxGet，請確認主程式或 Native Host 已註冊',
            !r?.ok,
          );
        });
        menuEl.appendChild(btn);
      }

      const items = Array.isArray(resp?.items) ? [...resp.items] : [];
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
        sSpan.textContent = `${sniffer.formatBytes(item.sizeBytes)} · ${item.url.slice(0, 46)}...`;
        btn.appendChild(tSpan);
        btn.appendChild(sSpan);
        btn.addEventListener('click', async () => {
          closeMenu();
          const r = isPlaylist
            ? await sniffer.dispatchMediaPicker({
                url: item.url,
                pageUrl: location.href,
                title: document.title,
                isDirectStream: true,
                mediaType: item.ext,
              })
            : await sniffer.dispatchDirectFile({
                url: item.url,
                pageUrl: location.href,
                title: document.title,
              });
          showToast(
            r?.ok
              ? '已傳送至 FluxGet 開始下載'
              : '無法連線 FluxGet，請確認主程式是否開啟',
            !r?.ok,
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
        offlineNote.textContent =
          '未連線至 FluxGet 主程式，啟動 FluxGet 後可載入您的雲端硬碟與 SMB 清單。';
        menuEl.appendChild(offlineNote);
      } else {
        const targets = Array.isArray(targetsResp.targets) ? targetsResp.targets : [];
        const lastDirs = targetsResp.lastTargetDirs || {};
        const expandedState = { box: null };

        for (const tgt of targets) {
          const { tBtn, detailBox } = buildTargetRow(
            tgt,
            lastDirs,
            isPlatform,
            items,
            expandedState,
          );
          menuEl.appendChild(tBtn);
          menuEl.appendChild(detailBox);
        }
      }

      if (!isPlatform && !modelHub && items.length === 0) {
        const empty = document.createElement('div');
        empty.className = 'fg-item-sub';
        empty.style.padding = '4px 6px';
        empty.textContent =
          '請先播放影片幾秒鐘以嗅探串流，或改用右鍵「使用 FluxGet 解析此頁影音」。';
        menuEl.appendChild(empty);
      }

      const muteBtn = document.createElement('button');
      muteBtn.type = 'button';
      muteBtn.className = 'fg-mute';
      muteBtn.textContent = `在 ${location.hostname} 隱藏懸浮下載鈕`;
      muteBtn.addEventListener('click', async () => {
        await sniffer.muteCurrentHost(location.hostname);
        closeMenu();
        if (typeof onHostMuted === 'function') {
          onHostMuted();
        }
      });
      menuEl.appendChild(muteBtn);

      menuEl.classList.add('open');
    });
  }

  function setVisible(visible, positionInfo = null) {
    if (!visible) {
      if (hostEl) hostEl.style.display = 'none';
      return;
    }
    ensureShadowUi();
    hostEl.style.display = 'block';
    currentVideo = positionInfo?.videoEl || null;
    if (pillBtn) {
      if (positionInfo?.modelHub && !positionInfo?.videoEl) {
        pillBtn.innerHTML = `<span class="fg-bolt">🤖</span><span>送入 FluxGet Model Hub</span>`;
      } else {
        pillBtn.innerHTML = `<span class="fg-bolt">⚡</span><span>FluxGet 下載此影片</span>`;
      }
    }
    if (wrapEl && positionInfo) {
      wrapEl.style.top = `${positionInfo.top}px`;
      wrapEl.style.right = `${positionInfo.right}px`;
    }
  }

  function containsTarget(target) {
    return Boolean(hostEl && hostEl.contains(target));
  }

  function isMenuOpen() {
    return menuOpen;
  }

  function setOnMuteCallback(fn) {
    onHostMuted = fn;
  }

  globalThis.__FluxGetFloatingUI = {
    ensureShadowUi,
    showToast,
    openMenu,
    closeMenu,
    isMenuOpen,
    containsTarget,
    setVisible,
    setOnMuteCallback,
  };
})();
