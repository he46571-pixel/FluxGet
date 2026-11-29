import React from 'react';
import { Archive, Code2, Download, FileText, Monitor, X } from 'lucide-react';
import { useDownloadStore } from '../../stores/useDownloadStore';

export const DownloadBundleModal: React.FC = () => {
  const open = useDownloadStore((s) => s.bundleModalOpen);
  const setOpen = useDownloadStore((s) => s.setBundleModalOpen);

  if (!open) return null;

  const items = [
    {
      id: 'all-in-one',
      title: '1. 完整總打包（Windows 執行檔 ＋ 可更新完整原始碼 ＋ 全部 MD 文件）',
      filename: 'FluxGet-Complete-All-In-One.zip',
      href: '/downloads/FluxGet-Complete-All-In-One.zip',
      badge: '最推薦・一次打包全部',
      desc: '內含免安裝 Windows 10/11 桌面執行檔 (FluxGet.exe)、Chrome/Edge 擴充功能、完整 Rust + Tauri + React 原始碼、一鍵更新編譯腳本與所有設計／開發紀錄 MD 檔。',
      icon: <Archive size={20} />,
      primary: true,
    },
    {
      id: 'win-portable',
      title: '2. Windows 10 / 11 免安裝桌面軟體包 (64-bit)',
      filename: 'FluxGet-Windows10-11-Portable-x64.zip',
      href: '/downloads/FluxGet-Windows10-11-Portable-x64.zip',
      badge: '解壓即用 (.exe)',
      desc: '僅含編譯完成的 FluxGet.exe、WebView2Loader.dll、fluxget-native-host.exe、瀏覽器擴充功能與使用手冊 MD，放到 Windows 10/11 解壓縮即可直接執行。',
      icon: <Monitor size={20} />,
      primary: false,
    },
    {
      id: 'source-updatable',
      title: '3. 未來可持續更新原始碼包 (Rust + Tauri v2 + React 19)',
      filename: 'FluxGet-Updatable-Source-Code.zip',
      href: '/downloads/FluxGet-Updatable-Source-Code.zip',
      badge: '二次開發 / 自動更新',
      desc: '乾淨不含暫存編譯檔的完整專案原始碼，內附 scripts/build-windows-installer.bat 與 GitHub Actions 自動打包設定，方便日後隨時改版升級。',
      icon: <Code2 size={20} />,
      primary: false,
    },
    {
      id: 'md-handbook',
      title: '4. 單獨下載完整規劃 ＋ 已完成開發紀錄 ＋ 未來更新指南 (.md)',
      filename: 'FluxGet_完整設計規劃與開發更新手冊.md',
      href: '/downloads/FluxGet_Project_Handbook.md',
      badge: 'Markdown 總手冊',
      desc: '單一完整 Markdown 文件：整合系統架構圖、1～64 線程防封鎖設計、本次完成的所有功能與檔案職責清單，以及未來擴充與 AI 接力更新指南。',
      icon: <FileText size={20} />,
      primary: false,
    },
  ];

  return (
    <div className="modal-backdrop" onClick={() => setOpen(false)}>
      <div className="modal-card" style={{ width: 'min(690px, 96vw)' }} onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <h2 style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <Download size={17} /> 下載 FluxGet 桌面軟體 (.exe)、完整原始碼與 MD 總手冊
          </h2>
          <button type="button" className="btn btn-icon btn-ghost" onClick={() => setOpen(false)}>
            <X size={16} />
          </button>
        </div>

        <div className="modal-body" style={{ gap: '10px' }}>
          {items.map((item) => (
            <div
              key={item.id}
              className="panel-box"
              style={{
                flexDirection: 'row',
                alignItems: 'center',
                justifyContent: 'space-between',
                gap: '14px',
                borderColor: item.primary ? 'var(--accent-primary)' : undefined,
              }}
            >
              <div style={{ display: 'flex', alignItems: 'flex-start', gap: '12px', minWidth: 0 }}>
                <div className="file-type-icon" style={{ marginTop: '2px' }}>
                  {item.icon}
                </div>
                <div style={{ minWidth: 0 }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
                    <strong style={{ fontSize: '13.2px', color: 'var(--text-primary)' }}>
                      {item.title}
                    </strong>
                    <span className={`badge ${item.primary ? 'badge-accent' : ''}`}>
                      {item.badge}
                    </span>
                  </div>
                  <p style={{ margin: '4px 0 0', fontSize: '12px', color: 'var(--text-secondary)' }}>
                    {item.desc}
                  </p>
                </div>
              </div>

              <a
                href={item.href}
                download={item.filename}
                className={`btn ${item.primary ? 'btn-primary' : ''}`}
                style={{ textDecoration: 'none', flexShrink: 0 }}
              >
                <Download size={14} /> 下載檔案
              </a>
            </div>
          ))}
        </div>

        <div className="modal-footer">
          <button type="button" className="btn" onClick={() => setOpen(false)}>
            關閉視窗
          </button>
        </div>
      </div>
    </div>
  );
};
