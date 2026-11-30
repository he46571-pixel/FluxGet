import React, { useEffect, useState } from 'react';
import { ArrowUp, Folder, FolderPlus, Loader2 } from 'lucide-react';
import { useRemoteBrowser } from '../../hooks/useRemoteBrowser';
import { fluxClient } from '../../ipc/client';
import type { RemoteTargetKind } from '../../ipc/types';
import { RemoteSortSearchBar } from './RemoteSortSearchBar';

interface CloudFolderPickerProps {
  targetKey: string;
  value: string;
  onSelect: (path: string) => void;
}

function parseTargetKey(targetKey: string): {
  targetKind: RemoteTargetKind;
  profileId: string | null;
} {
  if (targetKey === 'gdrive') {
    return { targetKind: 'gdrive', profileId: null };
  }
  if (targetKey.startsWith('webdav:')) {
    return { targetKind: 'webdav', profileId: targetKey.slice(7) || null };
  }
  if (targetKey.startsWith('smb:')) {
    return { targetKind: 'smb', profileId: targetKey.slice(4) || null };
  }
  if (targetKey === 'local' || targetKey.startsWith('local:')) {
    return {
      targetKind: 'local',
      profileId: targetKey.startsWith('local:') ? targetKey.slice(6) || null : null,
    };
  }
  return { targetKind: 'local', profileId: null };
}

export const CloudFolderPicker: React.FC<CloudFolderPickerProps> = ({
  targetKey,
  value,
  onSelect,
}) => {
  const { targetKind, profileId } = parseTargetKey(targetKey);
  const browser = useRemoteBrowser({
    targetKind,
    profileId,
    initialPath: value || (targetKind === 'gdrive' ? 'root' : ''),
    onlyFolders: true,
    pageSize: 100,
    autoLoad: false,
  });

  const [creating, setCreating] = useState(false);
  const [newFolderName, setNewFolderName] = useState('');
  const [creatingBusy, setCreatingBusy] = useState(false);

  const { loadInitial } = browser;
  const initialValueRef = React.useRef(value);
  useEffect(() => {
    initialValueRef.current = value;
  }, [value]);

  useEffect(() => {
    if (!targetKey) return;
    const { targetKind: kind, profileId: pid } = parseTargetKey(targetKey);
    const startPath = initialValueRef.current || (kind === 'gdrive' ? 'root' : '');
    void loadInitial(false, {
      targetKind: kind,
      profileId: pid,
      folderIdOrPath: startPath,
      onlyFolders: true,
    });
  }, [targetKey, loadInitial]);

  const handleCreateFolder = async () => {
    const trimmed = newFolderName.trim();
    if (!trimmed || !targetKey) return;
    setCreatingBusy(true);
    browser.setError(null);
    try {
      const created = await fluxClient.createUploadFolder(targetKey, browser.currentPath, trimmed);
      setNewFolderName('');
      setCreating(false);
      if (created) {
        onSelect(created);
        await browser.loadInitial(true, { folderIdOrPath: created });
      } else {
        await browser.loadInitial(true);
      }
    } catch (err) {
      browser.setError(err instanceof Error ? err.message : String(err));
    } finally {
      setCreatingBusy(false);
    }
  };

  if (!targetKey) return null;

  const folders = browser.items.filter((it) => it.isFolder);
  const busy = browser.loading || creatingBusy;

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
      <div
        style={{
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: '6px',
          flexWrap: 'wrap',
        }}
      >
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
          title={browser.currentPath || '/'}
        >
          📂 {browser.currentLabel || browser.currentPath || '/'}
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: '4px', flexShrink: 0 }}>
          <button
            type="button"
            className="btn"
            style={{ height: '26px', fontSize: '11px', padding: '0 8px' }}
            disabled={busy || !browser.canGoUp || browser.parentPath === null}
            onClick={() => {
              if (browser.parentPath !== null) {
                onSelect(browser.parentPath);
                void browser.navigateTo(browser.parentPath);
              }
            }}
          >
            <ArrowUp size={12} /> 上一層
          </button>
          <button
            type="button"
            className="btn"
            style={{ height: '26px', fontSize: '11px', padding: '0 8px' }}
            onClick={() => setCreating((v) => !v)}
          >
            <FolderPlus size={12} /> 新建
          </button>
        </div>
      </div>

      <RemoteSortSearchBar
        compact
        allowScopes={false}
        showSizeDateFilters={false}
        query={browser.query}
        onChange={browser.setQueryPatch}
        onRefresh={() => void browser.loadInitial(true)}
        loading={busy}
      />

      {creating && (
        <div style={{ display: 'flex', gap: '6px', alignItems: 'center' }}>
          <input
            type="text"
            className="input-control"
            style={{ fontSize: '12px', minHeight: '28px', padding: '4px 8px', flex: 1 }}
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
            className="btn btn-primary"
            style={{ height: '28px', fontSize: '11.5px', padding: '0 10px' }}
            disabled={busy || !newFolderName.trim()}
            onClick={() => void handleCreateFolder()}
          >
            建立
          </button>
        </div>
      )}

      {browser.loading ? (
        <div
          className="muted"
          style={{
            fontSize: '11.5px',
            display: 'flex',
            alignItems: 'center',
            gap: '6px',
            padding: '4px 0',
            color: 'var(--text-muted)',
          }}
        >
          <Loader2 size={12} className="spin" /> 正在自動偵測遠端現有資料夾...
        </div>
      ) : browser.error ? (
        <div style={{ fontSize: '11.5px', color: 'var(--status-danger)' }}>
          無法列舉資料夾：{browser.error}
        </div>
      ) : folders.length === 0 ? (
        <div style={{ fontSize: '11.5px', padding: '2px 0', color: 'var(--text-muted)' }}>
          （此目錄無符合的子資料夾，將直接存入目前目錄）
        </div>
      ) : (
        <div style={{ display: 'grid', gap: '6px' }}>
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
              const targetVal = targetKind === 'gdrive' ? f.id : f.path;
              const isSelected = value === targetVal || value === f.path;
              return (
                <button
                  key={f.id || f.path}
                  type="button"
                  className="btn"
                  style={{
                    height: '26px',
                    fontSize: '11.5px',
                    padding: '0 9px',
                    display: 'inline-flex',
                    alignItems: 'center',
                    gap: '5px',
                    borderColor: isSelected ? 'var(--accent-primary)' : undefined,
                    background: isSelected ? 'var(--accent-soft)' : undefined,
                    color: isSelected ? 'var(--accent-text)' : undefined,
                  }}
                  title={`點此進入並選取「${f.name}」`}
                  onClick={() => {
                    onSelect(targetVal);
                    void browser.navigateTo(targetVal);
                  }}
                >
                  <Folder size={12} />
                  <span>{f.name}</span>
                </button>
              );
            })}
          </div>
          {browser.hasMore && (
            <button
              type="button"
              className="btn"
              style={{ height: '24px', fontSize: '11px', justifySelf: 'start' }}
              disabled={browser.loadingMore}
              onClick={() => void browser.loadMore()}
            >
              {browser.loadingMore ? '載入更多中...' : '載入更多資料夾'}
            </button>
          )}
        </div>
      )}
    </div>
  );
};
