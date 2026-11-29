import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import './index.css'
import App from './App.tsx'
import { DropzoneCapsule } from './components/views/DropzoneCapsule.tsx'
import { ErrorBoundary } from './components/common/ErrorBoundary.tsx'

const tauriWindowLabel =
  typeof window !== 'undefined'
    ? (window as unknown as { __TAURI_INTERNALS__?: { metadata?: { currentWindow?: { label?: string } } } })
        .__TAURI_INTERNALS__?.metadata?.currentWindow?.label
    : undefined;

const isDropzone =
  tauriWindowLabel === 'dropzone' ||
  (typeof window !== 'undefined' &&
    new URLSearchParams(window.location.search).get('window') === 'dropzone');

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <ErrorBoundary>
      {isDropzone ? <DropzoneCapsule /> : <App />}
    </ErrorBoundary>
  </StrictMode>,
)
