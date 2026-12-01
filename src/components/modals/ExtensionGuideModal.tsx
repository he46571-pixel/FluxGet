import React from 'react';
import { Globe, CheckCircle2, X } from 'lucide-react';
import { useDownloadStore } from '../../stores/useDownloadStore';

export const ExtensionGuideModal: React.FC = () => {
  const open = useDownloadStore((s) => s.extensionGuideOpen);
  const setOpen = useDownloadStore((s) => s.setExtensionGuideOpen);
  const platform = useDownloadStore((s) => s.platform);

  if (!open) return null;

  return (
    <div className="modal-backdrop" onClick={() => setOpen(false)}>
      <div className="modal-card" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2 style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <Globe size={17} /> Chrome / Edge 類 IDM 自動接管與影音嗅探 (v0.8.0)
          </h2>
          <button type="button" className="btn btn-icon btn-ghost" onClick={() => setOpen(false)}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body" style={{ fontSize: '13px', lineHeight: 1.6 }}>
          <div className="alert-banner info">
            <CheckCircle2 size={16} style={{ flexShrink: 0, marginTop: '2px' }} />
            <div>
              <strong>本機接管服務運作中：</strong>{' '}
              <span className="mono">http://127.0.0.1:{platform?.bridgePort ?? 17890}</span>
              ，支援大檔案攔截、YouTube/各平台影音解析觸發與 <span className="mono">fluxget-native-host</span> 自動喚醒 <span className="mono">FluxGet.exe</span>。
            </div>
          </div>

          <div className="panel-box">
            <div className="panel-box-header">安裝與使用說明（Chrome / Microsoft Edge 通用）</div>
            <ol style={{ margin: '4px 0 0', paddingLeft: '20px', color: 'var(--text-secondary)', display: 'grid', gap: '6px' }}>
              <li>
                開啟瀏覽器網址列輸入 <span className="mono">edge://extensions</span> 或{' '}
                <span className="mono">chrome://extensions</span>，打開右上角「開發人員模式」，點擊「載入未封裝項目」選擇{' '}
                <span className="mono">browser-extension/</span>（或已載入者點擊「重新整理」套用 v0.8.0）。
              </li>
              <li>
                <strong>類 IDM 網頁懸浮下載鈕：</strong>瀏覽 YouTube、Bilibili、TikTok、X、IG 或任何含 HTML5 影片的網頁時，影片右上角會出現「⚡ FluxGet 下載此影片」懸浮膠囊，點擊即可連同 Cookie 送入 FluxGet 選擇 4K/1080p/MP3。
              </li>
              <li>
                <strong>串流即時嗅探：</strong>擴充圖示會自動標記目前分頁偵測到的 <span className="mono">.m3u8</span> / <span className="mono">.mp4</span> 串流數量，點開面板即可一鍵下載。
              </li>
            </ol>
          </div>
        </div>

        <div className="modal-footer">
          <button type="button" className="btn btn-primary" onClick={() => setOpen(false)}>
            了解，返回主畫面
          </button>
        </div>
      </div>
    </div>
  );
};
