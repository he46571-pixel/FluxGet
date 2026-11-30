import React from 'react';
import { FolderOpen, Loader2, Music, RefreshCw, Search, Video } from 'lucide-react';
import { isTauriRuntime } from '../../../ipc/client';
import type {
  MediaInstallProgress,
  MediaProbeResult,
  MediaToolsStatus,
} from '../../../ipc/types';
import { formatBytes } from '../../../utils/format';
import { AutoUploadSelector } from './AutoUploadSelector';
import { formatDuration, type AutoUploadFormState } from './types';

interface MediaParseTabProps {
  mediaUrl: string;
  setMediaUrl: (val: string) => void;
  mediaTitle: string;
  setMediaTitle: (val: string) => void;
  saveDir: string;
  setSaveDir: (val: string) => void;
  mediaTools: MediaToolsStatus | null;
  installingMediaTools: boolean;
  installProgress: MediaInstallProgress | null;
  mediaInstallError: string | null;
  mediaProbing: boolean;
  mediaResult: MediaProbeResult | null;
  mediaError: string | null;
  selectedFormatId: string;
  setSelectedFormatId: (val: string) => void;
  selectedPlaylistUrls: string[];
  setSelectedPlaylistUrls: React.Dispatch<React.SetStateAction<string[]>>;
  embedSubtitles: boolean;
  setEmbedSubtitles: (val: boolean) => void;
  autoUploadState: AutoUploadFormState;
  onAutoUploadChange: (patch: Partial<AutoUploadFormState>) => void;
  onInstallTools: () => Promise<void>;
  onProbeMedia: (targetUrl?: string) => Promise<void>;
  onPickSaveDir: () => Promise<void>;
}

const FALLBACK_FORMATS = [
  {
    formatId: 'best-auto',
    label: '最佳可用畫質 (自動合併音畫) · MP4',
    ext: 'mp4',
    resolution: 'Auto',
    fps: null,
    filesizeApprox: null,
    vcodec: null,
    acodec: null,
    isAudioOnly: false,
    selector: 'bestvideo+bestaudio/best',
  },
  {
    formatId: 'audio-mp3',
    label: '純音訊萃取 (最高音質) · MP3',
    ext: 'mp3',
    resolution: null,
    fps: null,
    filesizeApprox: null,
    vcodec: null,
    acodec: null,
    isAudioOnly: true,
    selector: 'bestaudio/best',
  },
  {
    formatId: 'audio-m4a',
    label: '純音訊原音封裝 · M4A',
    ext: 'm4a',
    resolution: null,
    fps: null,
    filesizeApprox: null,
    vcodec: null,
    acodec: null,
    isAudioOnly: true,
    selector: 'bestaudio[ext=m4a]/bestaudio/best',
  },
];

export const MediaParseTab: React.FC<MediaParseTabProps> = ({
  mediaUrl,
  setMediaUrl,
  mediaTitle,
  setMediaTitle,
  saveDir,
  setSaveDir,
  mediaTools,
  installingMediaTools,
  installProgress,
  mediaInstallError,
  mediaProbing,
  mediaResult,
  mediaError,
  selectedFormatId,
  setSelectedFormatId,
  selectedPlaylistUrls,
  setSelectedPlaylistUrls,
  embedSubtitles,
  setEmbedSubtitles,
  autoUploadState,
  onAutoUploadChange,
  onInstallTools,
  onProbeMedia,
  onPickSaveDir,
}) => {
  const inTauri = isTauriRuntime();

  return (
    <>
      <div className="panel-box" style={{ padding: '10px 12px' }}>
        <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '8px', flexWrap: 'wrap' }}>
          <div style={{ fontSize: '12px' }}>
            <strong>影音解析核心狀態：</strong>
            <span className={`badge ${mediaTools?.ytDlpInstalled ? 'badge-success' : 'badge-warning'}`} style={{ marginLeft: '6px' }}>
              yt-dlp {mediaTools?.ytDlpInstalled ? mediaTools.ytDlpVersion ?? '已安裝' : '未安裝'}
            </span>
            <span className={`badge ${mediaTools?.ffmpegInstalled ? 'badge-success' : 'badge-warning'}`} style={{ marginLeft: '6px' }}>
              ffmpeg {mediaTools?.ffmpegInstalled ? '已就緒' : '未安裝 (合併4K需使用)'}
            </span>
          </div>
          <button
            type="button"
            className="btn"
            style={{ height: '27px', fontSize: '11.5px' }}
            disabled={installingMediaTools}
            onClick={() => void onInstallTools()}
          >
            {installingMediaTools ? <Loader2 size={12} /> : <RefreshCw size={12} />}
            {installingMediaTools
              ? `安裝中 ${Math.round(installProgress?.percent ?? 0)}%...`
              : mediaTools?.ytDlpInstalled && mediaTools?.ffmpegInstalled
                ? '更新影音核心'
                : '一鍵安裝影音核心'}
          </button>
        </div>

        {installingMediaTools && (
          <div style={{ marginTop: '10px', display: 'flex', flexDirection: 'column', gap: '5px' }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', fontSize: '11.5px', gap: '8px' }}>
              <span style={{ color: 'var(--text-secondary)' }}>
                {installProgress?.stage || '正在連線下載影音核心元件...'}
              </span>
              <span className="num-tabular" style={{ color: 'var(--accent-text)', fontWeight: 600, whiteSpace: 'nowrap' }}>
                {installProgress && installProgress.totalBytes > 0
                  ? `${formatBytes(installProgress.downloadedBytes)} / ${formatBytes(installProgress.totalBytes)} (${Math.round(installProgress.percent)}%)`
                  : `${Math.round(installProgress?.percent ?? 0)}%`}
              </span>
            </div>
            <div className="progress-track" style={{ height: '6px' }}>
              <div
                className="progress-fill"
                style={{
                  width: `${Math.max(3, Math.min(100, Math.round(installProgress?.percent ?? 5)))}%`,
                  transition: 'width 200ms ease',
                }}
              />
            </div>
          </div>
        )}
        {mediaInstallError && (
          <div style={{ fontSize: '11.5px', color: 'var(--status-danger)', marginTop: '6px' }}>{mediaInstallError}</div>
        )}
      </div>

      <div className="form-field">
        <label>YouTube / B站 / TikTok / X / IG / HLS(.m3u8) 網址</label>
        <div style={{ display: 'flex', gap: '8px' }}>
          <input
            type="url"
            required
            autoFocus
            placeholder="https://www.youtube.com/watch?v=..."
            value={mediaUrl}
            onChange={(e) => setMediaUrl(e.target.value)}
            className="input-control mono"
          />
          <button
            type="button"
            className="btn btn-primary"
            disabled={mediaProbing || !mediaUrl.trim()}
            onClick={() => void onProbeMedia()}
          >
            {mediaProbing ? <Loader2 size={14} /> : <Search size={14} />}
            {mediaProbing ? '解析中...' : '解析畫質'}
          </button>
        </div>
      </div>

      {mediaError && <div className="alert-banner danger">{mediaError}</div>}

      {mediaResult && (
        <div className="media-preview-card">
          {mediaResult.thumbnail && (
            <img src={mediaResult.thumbnail} alt="" referrerPolicy="no-referrer" className="media-thumb" />
          )}
          <div className="media-preview-meta">
            <div className="media-preview-title">{mediaResult.title}</div>
            <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap', fontSize: '11.5px', color: 'var(--text-secondary)' }}>
              <span className="badge badge-accent">{mediaResult.extractor}</span>
              {mediaResult.uploader && <span>{mediaResult.uploader}</span>}
              <span>· {formatDuration(mediaResult.durationSecs)}</span>
              {mediaResult.isPlaylist && (
                <span className="badge badge-warning">
                  播放清單 ({mediaResult.playlistCount ?? '?'} 部)
                </span>
              )}
            </div>
          </div>
        </div>
      )}

      {mediaResult?.playlistItems && mediaResult.playlistItems.length > 1 && (
        <div className="panel-box" style={{ display: 'grid', gap: '8px', fontSize: '12px' }}>
          <div className="panel-box-header">
            <span>
              播放清單選集（已選 {selectedPlaylistUrls.length} / {mediaResult.playlistItems.length} 部）
            </span>
            <div style={{ display: 'flex', gap: '6px' }}>
              <button
                type="button"
                className="btn"
                style={{ height: '24px', padding: '0 8px', fontSize: '11px' }}
                onClick={() => setSelectedPlaylistUrls(mediaResult.playlistItems!.map((i) => i.url))}
              >
                全選
              </button>
              <button
                type="button"
                className="btn"
                style={{ height: '24px', padding: '0 8px', fontSize: '11px' }}
                onClick={() => setSelectedPlaylistUrls([])}
              >
                全不選
              </button>
            </div>
          </div>
          <div
            style={{
              maxHeight: '165px',
              overflowY: 'auto',
              display: 'grid',
              gap: '4px',
              paddingRight: '4px',
            }}
          >
            {mediaResult.playlistItems.map((ep) => {
              const checked = selectedPlaylistUrls.includes(ep.url);
              return (
                <label
                  key={`${ep.index}-${ep.url}`}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: 'space-between',
                    gap: '8px',
                    padding: '4px 6px',
                    borderRadius: '6px',
                    background: checked ? 'var(--accent-soft)' : 'transparent',
                    cursor: 'pointer',
                  }}
                >
                  <span style={{ display: 'flex', alignItems: 'center', gap: '6px', minWidth: 0 }}>
                    <input
                      type="checkbox"
                      className="task-checkbox"
                      checked={checked}
                      onChange={() =>
                        setSelectedPlaylistUrls((prev) =>
                          prev.includes(ep.url)
                            ? prev.filter((u) => u !== ep.url)
                            : [...prev, ep.url],
                        )
                      }
                    />
                    <span className="num-tabular" style={{ color: 'var(--text-muted)' }}>
                      #{ep.index}
                    </span>
                    <span
                      style={{
                        overflow: 'hidden',
                        textOverflow: 'ellipsis',
                        whiteSpace: 'nowrap',
                      }}
                      title={ep.title}
                    >
                      {ep.title}
                    </span>
                  </span>
                  {ep.durationSecs !== null && (
                    <span className="num-tabular" style={{ color: 'var(--text-muted)', flexShrink: 0 }}>
                      {formatDuration(ep.durationSecs)}
                    </span>
                  )}
                </label>
              );
            })}
          </div>
        </div>
      )}

      <div className="form-field">
        <label>選擇畫質 / 純音訊格式</label>
        <div className="format-grid">
          {(mediaResult?.formats ?? FALLBACK_FORMATS).map((fmt) => (
            <button
              key={fmt.formatId}
              type="button"
              className={`format-card ${selectedFormatId === fmt.formatId ? 'active' : ''}`}
              onClick={() => setSelectedFormatId(fmt.formatId)}
            >
              <div style={{ display: 'flex', alignItems: 'center', gap: '6px', fontWeight: 600, fontSize: '12px' }}>
                {fmt.isAudioOnly ? <Music size={13} /> : <Video size={13} />}
                <span>{fmt.label}</span>
              </div>
              <div style={{ fontSize: '11px', color: 'var(--text-muted)' }}>
                {fmt.filesizeApprox ? `約 ${formatBytes(fmt.filesizeApprox)}` : `格式 .${fmt.ext}`}
              </div>
            </button>
          ))}
        </div>
      </div>

      <div className="form-row-2">
        <div className="form-field">
          <label>儲存檔名 (選填，自動套用影片標題)</label>
          <input
            type="text"
            placeholder="留空依影片標題命名"
            value={mediaTitle}
            onChange={(e) => setMediaTitle(e.target.value)}
            className="input-control"
          />
        </div>
        <div className="form-field">
          <label>儲存目錄</label>
          <div style={{ display: 'flex', gap: '6px' }}>
            <input
              type="text"
              value={saveDir}
              onChange={(e) => setSaveDir(e.target.value)}
              className="input-control mono"
            />
            {inTauri && (
              <button type="button" className="btn" onClick={() => void onPickSaveDir()}>
                <FolderOpen size={14} />
              </button>
            )}
          </div>
        </div>
      </div>

      <label style={{ display: 'flex', alignItems: 'center', gap: '8px', cursor: 'pointer', fontSize: '12px' }}>
        <input
          type="checkbox"
          checked={embedSubtitles}
          onChange={(e) => setEmbedSubtitles(e.target.checked)}
        />
        下載並內嵌多語系字幕 (繁中 / 簡中 / 英文，需已安裝 ffmpeg)
      </label>

      <AutoUploadSelector state={autoUploadState} onChange={onAutoUploadChange} />
    </>
  );
};
