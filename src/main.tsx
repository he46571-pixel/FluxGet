import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import './index.css'
import App from './App.tsx'
import { DropzoneCapsule } from './components/views/DropzoneCapsule.tsx'
import { StandaloneCloudExplorerApp } from './components/views/StandaloneCloudExplorerApp.tsx'
import { ErrorBoundary } from './components/common/ErrorBoundary.tsx'

const tauriWindowLabel =
  typeof window !== 'undefined'
    ? (window as unknown as { __TAURI_INTERNALS__?: { metadata?: { currentWindow?: { label?: string } } } })
        .__TAURI_INTERNALS__?.metadata?.currentWindow?.label
    : undefined;

const searchParams =
  typeof window !== 'undefined' ? new URLSearchParams(window.location.search) : null;

const isDropzone =
  tauriWindowLabel === 'dropzone' ||
  searchParams?.get('window') === 'dropzone';

const isCloudExplorer =
  tauriWindowLabel === 'cloud-explorer' ||
  searchParams?.get('window') === 'cloud-explorer';

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <ErrorBoundary>
      {isDropzone ? (
        <DropzoneCapsule />
      ) : isCloudExplorer ? (
        <StandaloneCloudExplorerApp />
      ) : (
        <App />
      )}
    </ErrorBoundary>
  </StrictMode>,
)
