import React, { useMemo } from 'react';
import { KINETIC_LABELS } from '../../data/kineticConfig';
import { useMotionPreferences } from '../../hooks/useMotionPreferences';

export interface ThreadActivityBarsProps {
  readonly segmentSpeeds: readonly number[];
  readonly activeWorkers: number;
  readonly maxWorkers: number;
  readonly compact?: boolean;
}

const BAR_COUNT = 16;

export const ThreadActivityBars: React.FC<ThreadActivityBarsProps> = ({
  segmentSpeeds,
  activeWorkers,
  maxWorkers,
  compact = false,
}) => {
  const { effectiveMotion } = useMotionPreferences();

  const barHeights = useMemo(() => {
    const valid = segmentSpeeds.filter((v) => v > 0);
    const maxSeg = Math.max(1024, ...valid);
    const heights: number[] = [];

    if (valid.length > 0) {
      for (let i = 0; i < BAR_COUNT; i++) {
        const mapped = valid[i];
        if (mapped !== undefined) {
          const pct = Math.round(28 + Math.min(1, mapped / maxSeg) * 70);
          heights.push(pct);
        } else if (i < activeWorkers) {
          heights.push(36 - (i % 3) * 4);
        } else {
          heights.push(14);
        }
      }
      return heights;
    }

    const activeBars = Math.min(BAR_COUNT, Math.max(0, activeWorkers));
    for (let i = 0; i < BAR_COUNT; i++) {
      heights.push(i < activeBars ? 46 - ((i * 7) % 18) : 14);
    }
    return heights;
  }, [segmentSpeeds, activeWorkers]);

  const denominator = Math.max(1, maxWorkers || activeWorkers || BAR_COUNT);
  const utilizationPct = Math.min(
    100,
    Math.round((Math.min(activeWorkers, denominator) / denominator) * 100),
  );

  return (
    <div className={`thread-eq-wrap ${compact ? 'compact' : ''}`} data-motion={effectiveMotion}>
      <div className="thread-eq-header num-tabular">
        <span className="thread-eq-title">
          {activeWorkers}/{Math.max(activeWorkers, maxWorkers)} {KINETIC_LABELS.threadTitle}
        </span>
        <span className="thread-eq-pct">({utilizationPct}%)</span>
      </div>
      <div className="thread-eq-bars" role="img" aria-label={`活躍執行緒 ${activeWorkers} 條`}>
        {barHeights.map((pct, idx) => {
          const isHot = pct >= 28;
          return (
            <span
              key={idx}
              className={`thread-eq-bar ${isHot ? 'active' : 'idle'}`}
              style={{ height: `${pct}%` }}
            />
          );
        })}
      </div>
      {!compact && <div className="thread-eq-sub">{KINETIC_LABELS.threadSubtitle}</div>}
    </div>
  );
};

export default ThreadActivityBars;
