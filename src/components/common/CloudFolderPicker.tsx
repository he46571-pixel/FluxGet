import React, { useCallback, useEffect, useState } from 'react';
import { ArrowUp, Folder, FolderPlus, Loader2, RefreshCw } from 'lucide-react';
import { fluxClient } from '../../ipc/client';
import type { BrowseUploadFolderItem } from '../../ipc/types';

interface CloudFolderPickerProps {
  targetKey: string;
  value: string;
  onSelect: (path: string) => void;
}

export const CloudFolderPicker: React.FC<CloudFolderPickerProps> = ({
  targetKey,
  value,
  onSelect,
}) => {
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [currentPath, setCurrentPath] = useState('');
  const [currentLabel, setCurrentLabel] = useState('');
  const [parentPath, setParentPath] = useState<string | null>(null);
  const [canGoUp, setCanGoUp] = useState(false);
  const [folders, setFolders] = useState<BrowseUploadFolderItem[]>([]);
  const [creating, setCreating] = useState(false);
  const [newFolderName, setNewFolderName] = useState('');

  const loadDir = useCallback(
    async (pathToLoad: string, syncSelection = false) => {
      if (!targetKey) return;
      setLoading(true);
      setError(null);
      try {
        const res = await fluxClient.browseUploadTarget(targetKey, pathToLoad);
        setCurrentPath(res.currentPath ?? '');
        setCurrentLabel(res.currentLabel || res.currentPath || '/');
        setParentPath(res.parentPath ?? null);
        setCanGoUp(Boolean(res.canGoUp));
        setFolders(Array.isArray(res.folders) ? res.folders : []);
        if (syncSelection && res.currentPath !== undefined) {
          onSelect(res.currentPath);
        }
      } catch (err) {
        setError(err instanceof Error ? err.message : String(err));
        setFolders([]);
      } finally {
        setLoading(false);
      }
    },
    [targetKey, onSelect],
  );

  useEffect(() => {
    if (!targetKey) {
      setFolders([]);
      setError(null);
      return;
    }
    void loadDir(value || '', false);
  }, [targetKey]);

  const handleCreateFolder = async () => {
    const trimmed = newFolderName.trim();
    if (!trimmed || !targetKey) return;
    setLoading(true);
    setError(null);
    try {
      const created = await fluxClient.createUploadFolder(targetKey, currentPath, trimmed);
      setNewFolderName('');
      setCreating(false);
      if (created) {
        onSelect(created);
        await loadDir(created, false);
      } else {
        await loadDir(currentPath, false);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setLoading(false);
    }
  };

  if (!targetKey) return null;

  return (
    <div
      style={{
        border: '1px solid var(--border-subtle)',
        borderRadius: '8px',
        padding: '8px 10px',
        background: 'var(--bg-surface)',
        display: 'grid',
        gap: '6px',
      }}
    >
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: '6px', flexWrap: 'wrap' }}>
        <div
          className="mono"
          style={{
            fontSize: '11.5px',
            color: 'var(--accent-text)',
            overflow: 'hidden',
            textOverflow: 'ellipsis',
            whiteSpace: 'nowrap',
            flex: 1,
            minWidth: 0,
          }}
          title={currentPath || '/'}
        >
          📂 {currentLabel || currentPath || '/'}
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: '4px', flexShrink: 0 }}>
          <button
            type="button"
            className="btn-secondary"
            style={{ fontSize: '11px', padding: '3px 7px' }}
            disabled={loading || !canGoUp || parentPath === null}
            onClick={() => parentPath !== null && void loadDir(parentPath, true)}
          >
            <ArrowUp size={12} /> 上一層
          </button>
          <button
            type="button"
            className="btn-secondary"
            style={{ fontSize: '11px', padding: '3px 7px' }}
            disabled={loading}
            onClick={() => void loadDir(currentPath, false)}
            title="重新偵測遠端資料夾"
          >
            <RefreshCw size={12} />
          </button>
          <button
            type="button"
            className="btn-secondary"
            style={{ fontSize: '11px', padding: '3px 7px' }}
            onClick={() => setCreating((v) => !v)}
          >
            <FolderPlus size={12} /> 新建
          </button>
        </div>
      </div>

      {creating && (
        <div style={{ display: 'flex', gap: '6px', alignItems: 'center' }}>
          <input
            type="text"
            className="input-control"
            style={{ fontSize: '12px', padding: '4px 8px', flex: 1 }}
            placeholder="輸入新資料夾名稱..."
            value={newFolderName}
            onChange={(e) => setNewFolderName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault();
                void handleCreateFolder();
              }
            }}
          />
          <button
            type="button"
            className="btn-primary"
            style={{ fontSize: '11.5px', padding: '4px 10px' }}
            disabled={loading || !newFolderName.trim()}
            onClick={() => void handleCreateFolder()}
          >
            建立
          </button>
        </div>
      )}

      {loading ? (
        <div className="muted" style={{ fontSize: '11.5px', display: 'flex', alignItems: 'center', gap: '6px', padding: '4px 0' }}>
          <Loader2 size={12} className="spin" /> 正在自動偵測遠端現有資料夾...
        </div>
      ) : error ? (
        <div style={{ fontSize: '11.5px', color: 'var(--status-danger)' }}>
          無法列舉資料夾：{error}
        </div>
      ) : folders.length === 0 ? (
        <div className="muted" style={{ fontSize: '11.5px', padding: '2px 0' }}>
          （此目錄無子資料夾，將直接存入目前目錄）
        </div>
      ) : (
        <div
          style={{
            display: 'flex',
            flexWrap: 'wrap',
            gap: '5px',
            maxHeight: '118px',
            overflowY: 'auto',
          }}
        >
          {folders.map((f) => {
            const isSelected = value === f.path;
            return (
              <button
                key={f.path}
                type="button"
                className="btn-secondary"
                style={{
                  fontSize: '11.5px',
                  padding: '4px 9px',
                  display: 'inline-flex',
                  alignItems: 'center',
                  gap: '5px',
                  borderColor: isSelected ? 'var(--accent-color)' : undefined,
                  background: isSelected ? 'var(--accent-soft)' : undefined,
                  color: isSelected ? 'var(--accent-text)' : undefined,
                }}
                title={`點此進入並選取「${f.name}」`}
                onClick={() => void loadDir(f.path, true)}
              >
                <Folder size={12} />
                <span>{f.name}</span>
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
};
