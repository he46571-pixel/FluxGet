import React from 'react';
import type { TaskStatus } from '../../ipc/types';
import { useMotionPreferences } from '../../hooks/useMotionPreferences';
import { formatEta } from '../../utils/format';
import { RollingSpeedValue } from './RollingSpeedValue';

export interface KineticProgressBarProps {
  readonly percent: number;
  readonly status: TaskStatus;
  readonly speedBps?: number;
  readonly etaSeconds?: number | null;
  readonly showMetaRow?: boolean;
  readonly compact?: boolean;
}

export const KineticProgressBar: React.FC<KineticProgressBarProps> = ({
  percent,
  status,
  speedBps = 0,
  etaSeconds = null,
  showMetaRow = false,
  compact = false,
}) => {
  const { shouldWaveProgress } = useMotionPreferences();

  const isRunning =
    status === 'downloading' || status === 'probing' || status === 'verifying';
  const isCompleted = status === 'completed';
  const clamped = isCompleted ? 100 : Math.max(0, Math.min(100, percent));

  const stateClass = isCompleted
    ? 'completed'
    : status === 'error'
      ? 'error'
      : status === 'paused' || status === 'queued'
        ? 'paused'
        : 'active';

  const track = (
    <div className={`kinetic-progress-track ${compact ? 'compact' : ''}`}>
      <div
        className={`kinetic-progress-fill ${stateClass}`}
        style={{ width: `${clamped.toFixed(1)}%` }}
      >
        {isRunning && shouldWaveProgress && clamped > 1.5 && (
          <svg
            className="wave-track"
            preserveAspectRatio="none"
            viewBox="0 0 200 12"
            aria-hidden="true"
          >
            <path
              d="M0,6 Q12.5,1.5 25,6 T50,6 T75,6 T100,6 T125,6 T150,6 T175,6 T200,6 L200,12 L0,12 Z"
              className="wave-fill-layer"
            />
            <path
              d="M0,6 Q12.5,1.5 25,6 T50,6 T75,6 T100,6 T125,6 T150,6 T175,6 T200,6"
              className="wave-stroke-layer"
            />
          </svg>
        )}
      </div>
    </div>
  );

  if (!showMetaRow) {
    return track;
  }

  return (
    <div className="kinetic-progress-row">
      <span className="kinetic-progress-pct num-tabular">{clamped.toFixed(1)}%</span>
      {track}
      <div className="kinetic-progress-stats num-tabular">
        {isRunning ? (
          <>
            <RollingSpeedValue
              speedBps={speedBps}
              prefix="↓ "
              className="kinetic-progress-speed"
            />
            <span className="kinetic-eta-chip">
              {etaSeconds !== null && etaSeconds !== undefined ? formatEta(etaSeconds) : '--:--'}
            </span>
          </>
        ) : isCompleted ? (
          <span className="kinetic-progress-done-tag">已完成 · 100%</span>
        ) : status === 'paused' ? (
          <span className="kinetic-eta-chip">已保留斷點</span>
        ) : status === 'error' ? (
          <span className="kinetic-progress-err-tag">需要處理</span>
        ) : (
          <span className="kinetic-eta-chip">排隊等候</span>
        )}
      </div>
    </div>
  );
};

export default KineticProgressBar;
