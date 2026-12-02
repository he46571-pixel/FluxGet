import React, { useEffect } from 'react';
import { windowClose } from '../../ipc/client';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { ArchivePreviewModal } from '../modals/ArchivePreviewModal';
import { CloudExplorerModal } from '../modals/CloudExplorerModal';
import { CloudSafetyModal } from '../modals/CloudSafetyModal';

export const StandaloneCloudExplorerApp: React.FC = () => {
  const initialize = useDownloadStore((s) => s.initialize);
  const cloudSafetyOpen = useDownloadStore((s) => s.cloudSafetyOpen);
  const setCloudSafetyOpen = useDownloadStore((s) => s.setCloudSafetyOpen);
  const toast = useDownloadStore((s) => s.toast);

  useEffect(() => {
    const cleanup = initialize();
    return cleanup;
  }, [initialize]);

  return (
    <>
      <CloudExplorerModal open standalone onClose={() => void windowClose()} />
      <ArchivePreviewModal />
      {cloudSafetyOpen && (
        <CloudSafetyModal open={cloudSafetyOpen} onClose={() => setCloudSafetyOpen(false)} />
      )}
      {toast && (
        <div
          style={{
            position: 'fixed',
            bottom: '18px',
            right: '18px',
            zIndex: 9999,
            maxWidth: '420px',
            padding: '10px 14px',
            borderRadius: '10px',
            fontSize: '12.5px',
            fontWeight: 500,
            boxShadow: 'var(--shadow-lg)',
            backdropFilter: 'blur(20px)',
            background:
              toast.kind === 'error'
                ? 'var(--status-danger)'
                : toast.kind === 'success'
                  ? 'var(--status-success)'
                  : 'var(--bg-surface-elevated)',
            color: toast.kind === 'info' ? 'var(--text-primary)' : '#ffffff',
            border: '1px solid var(--border-strong)',
          }}
        >
          {toast.text}
        </div>
      )}
    </>
  );
};
