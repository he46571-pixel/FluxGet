const statusEl = document.getElementById('bridgeStatus');
const parsePageBtn = document.getElementById('parsePageBtn');
const modelHubBtn = document.getElementById('modelHubBtn');
const streamListEl = document.getElementById('streamList');
const enabledToggle = document.getElementById('enabledToggle');
const floatingToggle = document.getElementById('floatingToggle');
const muteHostToggle = document.getElementById('muteHostToggle');
const minSizeInput = document.getElementById('minSizeInput');
const threadsInput = document.getElementById('threadsInput');
const msgLine = document.getElementById('msgLine');

let currentTab = null;
let currentHost = '';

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

async function checkBridge() {
  try {
    const res = await fetch('http://127.0.0.1:17890/api/v1/health');
    if (res.ok) {
      const data = await res.json().catch(() => null);
      statusEl.textContent = data?.version ? `已連線 v${data.version}` : '已連線';
      statusEl.className = 'pill';
      return;
    }
  } catch {
    // offline
  }
  statusEl.textContent = '待喚醒';
  statusEl.className = 'pill off';
}

async function loadTabMedia() {
  const tabs = await chrome.tabs.query({ active: true, currentWindow: true });
  currentTab = tabs[0] || null;
  if (!currentTab) return;

  try {
    currentHost = new URL(currentTab.url || '').hostname;
  } catch {
    currentHost = '';
  }

  chrome.storage.local.get(
    ['enabled', 'floatingBtnEnabled', 'minSizeMb', 'defaultThreads', 'mutedHosts'],
    (cfg) => {
      enabledToggle.checked = cfg.enabled !== false;
      floatingToggle.checked = cfg.floatingBtnEnabled !== false;
      minSizeInput.value = String(cfg.minSizeMb ?? 2);
      threadsInput.value = String(cfg.defaultThreads ?? 16);
      const muted = Array.isArray(cfg.mutedHosts) ? cfg.mutedHosts : [];
      muteHostToggle.checked = Boolean(currentHost && muted.includes(currentHost));
    },
  );

  chrome.runtime.sendMessage(
    {
      type: 'GET_TAB_MEDIA',
      tabId: currentTab.id,
      pageUrl: currentTab.url,
      pageTitle: currentTab.title,
    },
    (resp) => {
      if (modelHubBtn) {
        if (resp?.modelHub) {
          modelHubBtn.style.display = 'block';
          modelHubBtn.textContent = `🤖 送入 FluxGet Model Hub (${resp.modelHub.label})`;
        } else {
          modelHubBtn.style.display = 'none';
        }
      }
      const items = Array.isArray(resp?.items) ? resp.items : [];
      if (items.length === 0) {
        streamListEl.innerHTML =
          '<div class="hint">尚無偵測到串流（播放網頁影片後會自動出現在此）</div>';
        return;
      }
      streamListEl.innerHTML = '';
      for (const item of items) {
        const row = document.createElement('div');
        row.className = 'stream-item';
        const isPlaylist = item.ext === 'm3u8' || item.ext === 'mpd';

        const meta = document.createElement('div');
        meta.className = 'stream-meta';
        const nameDiv = document.createElement('div');
        nameDiv.className = 'stream-name';
        nameDiv.textContent = `${item.kind} (.${item.ext})`;
        const subDiv = document.createElement('div');
        subDiv.className = 'stream-sub';
        subDiv.textContent = `${formatBytes(item.sizeBytes)} · ${item.url}`;
        meta.appendChild(nameDiv);
        meta.appendChild(subDiv);

        const btn = document.createElement('button');
        btn.type = 'button';
        btn.className = 'btn-mini';
        btn.textContent = '下載';
        btn.addEventListener('click', () => {
          chrome.runtime.sendMessage(
            {
              type: isPlaylist ? 'DISPATCH_MEDIA_PICKER' : 'DISPATCH_DIRECT_FILE',
              url: item.url,
              pageUrl: currentTab.url,
              title: currentTab.title,
              isDirectStream: true,
              mediaType: item.ext,
            },
            (r) => {
              msgLine.textContent = r?.ok
                ? '✅ 已傳送至 FluxGet！'
                : '❌ 傳送失敗，請確認 FluxGet 主程式或 Native Host 已就緒';
            },
          );
        });

        row.appendChild(meta);
        row.appendChild(btn);
        streamListEl.appendChild(row);
      }
    },
  );
}

parsePageBtn.addEventListener('click', () => {
  if (!currentTab?.url || !currentTab.url.startsWith('http')) {
    msgLine.textContent = '目前分頁不是可解析的網頁網址。';
    return;
  }
  chrome.runtime.sendMessage(
    {
      type: 'DISPATCH_MEDIA_PICKER',
      url: currentTab.url,
      pageUrl: currentTab.url,
      title: currentTab.title,
      isDirectStream: false,
      mediaType: 'platform',
    },
    (r) => {
      msgLine.textContent = r?.ok
        ? '✅ 已開啟 FluxGet 影音畫質選擇視窗！'
        : '❌ 無法連線 FluxGet，請確認主程式或 Native Host 已安裝';
    },
  );
});

if (modelHubBtn) {
  modelHubBtn.addEventListener('click', () => {
    if (!currentTab?.url || !currentTab.url.startsWith('http')) {
      msgLine.textContent = '目前分頁不是可送入 Model Hub 的網頁網址。';
      return;
    }
    chrome.runtime.sendMessage(
      {
        type: 'DISPATCH_MODEL_HUB_HANDOFF',
        url: currentTab.url,
        title: currentTab.title,
      },
      (r) => {
        msgLine.textContent = r?.ok
          ? '✅ 已送入 FluxGet Model Hub！'
          : '❌ 無法連線 FluxGet，請確認主程式或 Native Host 已安裝';
      },
    );
  });
}

function saveConfig() {
  chrome.storage.local.get(['mutedHosts'], (cfg) => {
    let muted = Array.isArray(cfg.mutedHosts) ? [...cfg.mutedHosts] : [];
    if (currentHost) {
      if (muteHostToggle.checked && !muted.includes(currentHost)) {
        muted.push(currentHost);
      } else if (!muteHostToggle.checked) {
        muted = muted.filter((h) => h !== currentHost);
      }
    }
    chrome.storage.local.set({
      enabled: enabledToggle.checked,
      floatingBtnEnabled: floatingToggle.checked,
      minSizeMb: Math.max(0, Number(minSizeInput.value) || 0),
      defaultThreads: Math.min(64, Math.max(1, Number(threadsInput.value) || 16)),
      mutedHosts: muted,
    });
  });
}

enabledToggle.addEventListener('change', saveConfig);
floatingToggle.addEventListener('change', saveConfig);
muteHostToggle.addEventListener('change', saveConfig);
minSizeInput.addEventListener('change', saveConfig);
threadsInput.addEventListener('change', saveConfig);

void checkBridge();
void loadTabMedia();
