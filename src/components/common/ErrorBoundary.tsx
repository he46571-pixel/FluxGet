import React from 'react';

interface ErrorBoundaryState {
  hasError: boolean;
  message: string;
}

export class ErrorBoundary extends React.Component<
  { children: React.ReactNode },
  ErrorBoundaryState
> {
  constructor(props: { children: React.ReactNode }) {
    super(props);
    this.state = { hasError: false, message: '' };
  }

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return {
      hasError: true,
      message: error?.message || String(error),
    };
  }

  override componentDidCatch(error: Error) {
    console.error('FluxGet UI render error:', error);
  }

  override render() {
    if (this.state.hasError) {
      return (
        <div
          style={{
            width: '100vw',
            height: '100vh',
            display: 'flex',
            flexDirection: 'column',
            alignItems: 'center',
            justifyContent: 'center',
            gap: '12px',
            padding: '24px',
            background: 'var(--bg-app, #1e1e20)',
            color: 'var(--text-primary, #ffffff)',
            fontFamily: 'var(--font-sans, sans-serif)',
          }}
        >
          <h2 style={{ margin: 0, fontSize: '18px' }}>FluxGet 介面渲染發生異常</h2>
          <p style={{ margin: 0, fontSize: '13px', opacity: 0.75, maxWidth: '520px', textAlign: 'center' }}>
            {this.state.message}
          </p>
          <button
            type="button"
            className="btn btn-primary"
            onClick={() => window.location.reload()}
          >
            重新載入介面
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}
