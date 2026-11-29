import React from 'react';
import { AlertTriangle, CheckCircle2, Cloud, Gauge, ShieldAlert, ShieldCheck, X } from 'lucide-react';

interface CloudSafetyModalProps {
  open: boolean;
  onClose: () => void;
}

export const CloudSafetyModal: React.FC<CloudSafetyModalProps> = ({ open, onClose }) => {
  if (!open) return null;

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: 'min(780px, 95vw)', maxHeight: '88vh' }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="modal-header">
          <div className="modal-title">
            <ShieldCheck size={17} style={{ color: '#38bdf8' }} />
            <span>雲端硬碟 / Rclone 與多線程安全規則指南</span>
          </div>
          <button type="button" className="btn btn-icon" onClick={onClose} aria-label="關閉">
            <X size={15} />
          </button>
        </div>

        <div className="modal-body" style={{ overflowY: 'auto', display: 'grid', gap: '14px', fontSize: '12.5px', lineHeight: 1.65 }}>
          <div className="alert-banner info">
            <Cloud size={15} style={{ flexShrink: 0, marginTop: '2px' }} />
            <div>
              <strong>核心原則：</strong>多線程越多不代表一定越快——網盤與分享站若偵測到瞬間異常高並發（HTTP 403 / 429），反而會暫時限流或中斷連線。依照來源特性調整線程數，才是最穩最快的策略。
            </div>
          </div>

          <div className="panel-box" style={{ display: 'grid', gap: '10px' }}>
            <div className="panel-box-header">
              <span style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
                <AlertTriangle size={14} style={{ color: 'var(--status-warning)' }} />
                Google Drive 官方配額與 Rclone 實戰規則（會被封鎖嗎？）
              </span>
            </div>
            <div style={{ display: 'grid', gap: '8px', color: 'var(--text-secondary)' }}>
              <div>
                <strong style={{ color: 'var(--text-primary)' }}>1. 每日滾動上傳上限：750 GB / 24 小時</strong>
                <div>
                  單一 Google 帳號每 24 小時滾動累計上傳最多 <strong>750 GB</strong>（正在傳輸中的最後一個大檔通常會允許傳完）。超額後會報錯 <code>403 userRateLimitExceeded</code> / <code>upload limit exceeded</code>，需等待約 24 小時自動恢復，<strong>不會直接刪除或永久封禁帳號</strong>。
                </div>
              </div>
              <div>
                <strong style={{ color: 'var(--text-primary)' }}>2. 每日下載上限：約 10 TB / 24 小時（含單檔熱門限制）</strong>
                <div>
                  一般帳號 24 小時總下載流量可達約 10 TB，但<strong>「公開分享連結」或「與我共用」若短時間多人存取或單人狂開 32～64 線程</strong>，會觸發 <code>403 downloadQuotaExceeded</code> 暫鎖該檔案下載 24 小時。
                </div>
              </div>
              <div>
                <strong style={{ color: 'var(--text-primary)' }}>3. API 請求速率上限（TPS / QPS 限流保護）</strong>
                <div>
                  Google Drive 官方 API 建議每秒請求控制在 <strong>8～10 TPS</strong>。大量列舉資料夾（尤其是「與我共用」）或開啟過多並發容易遇到 <code>403 User Rate Limit Exceeded</code> / <code>429 Too Many Requests</code>。
                  <br />• <strong>共用 OAuth 金鑰提醒：</strong>Rclone 內建 OAuth Client ID 為全球網友共享配額，高峰期較容易擁擠；若您是重度大容量搬運玩家，建議至 Google Cloud Console 建立自己的「自訂 Client ID」切換直連模式，即可享獨立 API 配額池。
                  <br />• <strong>FluxGet 內建防護：</strong>已預設啟用 <code>--tpslimit 10</code>、<code>--vfs-fast-fingerprint</code>、<code>--drive-list-chunk 1000</code> 與 <code>--drive-skip-gdocs</code> 降低 70% 以上無效請求。
                </div>
              </div>
            </div>
          </div>

          <div className="panel-box" style={{ display: 'grid', gap: '10px' }}>
            <div className="panel-box-header">
              <span style={{ display: 'flex', alignItems: 'center', gap: '6px' }}>
                <Gauge size={14} style={{ color: '#30d158' }} />
                各類網站「安全建議線程數」速查表
              </span>
            </div>

            <div style={{ display: 'grid', gap: '8px' }}>
              {[
                {
                  badge: '4 ～ 8 線程',
                  color: '#30d158',
                  title: 'Google Drive (Rclone / API) · Mega · OneDrive · Dropbox',
                  desc: '商業網盤對單 IP 同時開啟超過 16 條 Range 連線極敏感，4～8 線程＋同時 2～3 個任務最穩，不易被鎖 403/429，反而跑得比 32 線程更快更不掉線。',
                },
                {
                  badge: '4 ～ 16 線程',
                  color: '#38bdf8',
                  title: 'OpenList / Alist 資源站（如 openlist.chenqunxue.com）',
                  desc: '取決於站點後方掛載的儲存：若為阿里雲盤 / 115 / 誇克 / Google Drive 代理直連，建議控制在 4～8 線程以免站方或網盤風控鎖帳；若後端為本機 NAS 或物件儲存，可放心開至 12～16 線程。',
                },
                {
                  badge: '16 ～ 32 線程',
                  color: '#a855f7',
                  title: '自架 NAS (WebDAV / Synology / QNAP) · 大型高速 CDN',
                  desc: 'GitHub Releases、HuggingFace、系統 ISO 鏡像或區網 Synology/QNAP NAS 均無嚴格 API 併發懲罰，建議設定 16～32 線程（最大可至 64），充分發揮 FluxGet 動態 Work-Stealing 榨乾頻寬。',
                },
                {
                  badge: '1 ～ 4 線程',
                  color: '#f59e0b',
                  title: '防爬蟲小站 · 嚴格 Cloudflare WAF · 限速空間',
                  desc: '此類伺服器超過 4～6 條連線常直接回傳 HTTP 429 或封鎖臨時 Token。FluxGet 亦內建 Anti-Ban 自動降載機制，一旦偵測 429 會自動縮減並發保護 Session。',
                },
              ].map((row) => (
                <div
                  key={row.title}
                  style={{
                    padding: '9px 11px',
                    borderRadius: '8px',
                    border: '1px solid var(--border-subtle)',
                    background: 'var(--bg-sidebar)',
                    display: 'grid',
                    gap: '4px',
                  }}
                >
                  <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
                    <strong style={{ color: 'var(--text-primary)' }}>{row.title}</strong>
                    <span
                      className="badge"
                      style={{
                        background: `${row.color}22`,
                        color: row.color,
                        border: `1px solid ${row.color}55`,
                        fontWeight: 700,
                      }}
                    >
                      建議 {row.badge}
                    </span>
                  </div>
                  <div style={{ color: 'var(--text-secondary)', fontSize: '12px' }}>{row.desc}</div>
                </div>
              ))}
            </div>
          </div>

          <div className="alert-banner warning">
            <ShieldAlert size={15} style={{ flexShrink: 0, marginTop: '2px' }} />
            <div>
              <strong>多線程上傳建議：</strong>本機多檔案/資料夾同步上傳至 WebDAV / Rclone Google Drive 時，建議設定 <strong>4～6 並發線程</strong>，搭配「跳過同名檔案」避免重複覆寫消耗每日 750 GB 配額。
            </div>
          </div>
        </div>

        <div className="modal-footer">
          <button type="button" className="btn btn-primary" onClick={onClose}>
            <CheckCircle2 size={14} /> 我已瞭解規則
          </button>
        </div>
      </div>
    </div>
  );
};
