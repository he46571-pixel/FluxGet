import React, { useEffect, useRef, useState } from 'react';
import { Activity, ChevronDown, ChevronUp } from 'lucide-react';
import { getSpeedSmoothingMeta, KINETIC_LABELS } from '../../data/kineticConfig';
import { useMotionPreferences } from '../../hooks/useMotionPreferences';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { formatSpeed } from '../../utils/format';
import { drawSmoothSpeedWaveform } from '../../utils/waveformCanvas';
import { RollingSpeedValue } from './RollingSpeedValue';
import { ThreadActivityBars } from './ThreadActivityBars';

export interface TelemetryRibbonProps {
  readonly className?: string;
}

export const TelemetryRibbon: React.FC<TelemetryRibbonProps> = ({ className = '' }) => {
  const globalSpeedBps = useDownloadStore((s) => s.globalSpeedBps);
  const btDownloadSpeedBps = useDownloadStore((s) => s.btDownloadSpeedBps);
  const btUploadSpeedBps = useDownloadStore((s) => s.btUploadSpeedBps);
  const btActiveCount = useDownloadStore((s) => s.btActiveCount);
  const activeTaskCount = useDownloadStore((s) => s.activeTaskCount);
  const activeWorkerCount = useDownloadStore((s) => s.activeWorkerCount);
  const globalSpeedHistory = useDownloadStore((s) => s.globalSpeedHistory);
  const activeSegmentSpeeds = useDownloadStore((s) => s.activeSegmentSpeeds);
  const settings = useDownloadStore((s) => s.settings);
  const theme = useDownloadStore((s) => s.theme);
  const collapsed = useDownloadStore((s) => s.telemetryRibbonCollapsed);
  const toggleCollapsed = useDownloadStore((s) => s.toggleTelemetryRibbon);

  const [manualIdleExpanded, setManualIdleExpanded] = useState(false);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const peakRef = useRef<number>(512 * 1024);

  const { shouldAnimate } = useMotionPreferences();

  const totalDownSpeed = globalSpeedBps + btDownloadSpeedBps;
  const totalActiveTasks = activeTaskCount + btActiveCount;
  const isBusy = totalActiveTasks > 0 || totalDownSpeed > 0;
  const isExpanded = !collapsed && (isBusy || manualIdleExpanded);
  const smoothingMeta = getSpeedSmoothingMeta(settings?.speedSmoothingMode);
  const maxThreads = Math.max(16, settings?.defaultMaxConnections ?? 16);

  useEffect(() => {
    if (!isExpanded) return;
    const canvas = canvasRef.current;
    if (!canvas) return;
    drawSmoothSpeedWaveform(canvas, {
      history: globalSpeedHistory,
      currentSpeedBps: totalDownSpeed,
      peakRef,
      height: 58,
      showPeakLabel: false,
      showGlowTip: true,
      animated: shouldAnimate,
    });
  }, [isExpanded, globalSpeedHistory, totalDownSpeed, theme, shouldAnimate]);

  if (!isExpanded) {
    return (
      <div className={`telemetry-ribbon-collapsed ${className}`}>
        <div className="telemetry-ribbon-collapsed-left">
          <span className={`kinetic-live-dot ${isBusy ? 'live' : 'idle'}`} />
          <Activity size={13} className="telemetry-accent-icon" />
          <span className="telemetry-collapsed-label">
            {isBusy ? KINETIC_LABELS.telemetryTitle : KINETIC_LABELS.idleBannerHint}
          </span>
          {isBusy && (
            <RollingSpeedValue
              speedBps={totalDownSpeed}
              prefix="↓ "
              className="telemetry-collapsed-speed"
            />
          )}
          <span className="telemetry-mode-chip">{smoothingMeta.badgeText}</span>
        </div>

        <button
          type="button"
          className="telemetry-toggle-btn"
          onClick={() => {
            if (collapsed) {
              toggleCollapsed();
            }
            setManualIdleExpanded(true);
          }}
        >
          <span>{KINETIC_LABELS.expandLabel}</span>
          <ChevronDown size={13} />
        </button>
      </div>
    );
  }

  return (
    <section
      className={`telemetry-ribbon ${className}`}
      aria-label={KINETIC_LABELS.telemetryTitle}
    >
      <div className="telemetry-ribbon-speed">
        <div className="telemetry-speed-headline">
          <RollingSpeedValue speedBps={totalDownSpeed} className="telemetry-speed-num" />
          <span className="telemetry-mode-chip active">
            <span className={`kinetic-live-dot ${isBusy ? 'live' : 'idle'}`} />
            {smoothingMeta.badgeText}
          </span>
        </div>
        <div className="telemetry-speed-sub num-tabular">
          <span>{KINETIC_LABELS.telemetryTitle}</span>
          {btUploadSpeedBps > 0 && (
            <span className="telemetry-up-hint"> · ↑ {formatSpeed(btUploadSpeedBps)}</span>
          )}
        </div>
      </div>

      <div className="telemetry-ribbon-wave">
        <canvas ref={canvasRef} className="telemetry-wave-canvas" />
      </div>

      <div className="telemetry-ribbon-right">
        <ThreadActivityBars
          segmentSpeeds={activeSegmentSpeeds}
          activeWorkers={activeWorkerCount}
          maxWorkers={maxThreads}
        />
        <button
          type="button"
          className="telemetry-toggle-btn"
          onClick={() => {
            if (isBusy) {
              toggleCollapsed();
            } else {
              setManualIdleExpanded(false);
            }
          }}
          title="收合動感速率橫幅為精簡膠囊"
        >
          <span>{KINETIC_LABELS.collapseLabel}</span>
          <ChevronUp size={13} />
        </button>
      </div>
    </section>
  );
};

export default TelemetryRibbon;
