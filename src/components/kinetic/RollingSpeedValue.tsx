import React from 'react';
import { useMotionPreferences } from '../../hooks/useMotionPreferences';
import { useSmoothedDisplaySpeed } from '../../hooks/useSmoothedDisplaySpeed';
import { formatSpeed } from '../../utils/format';

export interface RollingSpeedValueProps {
  readonly speedBps: number;
  readonly prefix?: string;
  readonly className?: string;
  readonly zeroLabel?: string;
}

export const RollingSpeedValue: React.FC<RollingSpeedValueProps> = ({
  speedBps,
  prefix = '',
  className = '',
  zeroLabel,
}) => {
  const { shouldAnimate } = useMotionPreferences();
  const displayBps = useSmoothedDisplaySpeed(speedBps, shouldAnimate);
  const effectiveBps = speedBps === 0 && displayBps < 256 ? 0 : displayBps;

  if (zeroLabel !== undefined && speedBps <= 0 && effectiveBps <= 0) {
    return <span className={`num-tabular rolling-speed-value ${className}`}>{zeroLabel}</span>;
  }

  return (
    <span className={`num-tabular rolling-speed-value ${className}`}>
      {prefix}
      {formatSpeed(effectiveBps)}
    </span>
  );
};

export default RollingSpeedValue;
