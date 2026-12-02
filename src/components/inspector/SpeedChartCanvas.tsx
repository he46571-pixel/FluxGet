import React, { useEffect, useRef } from 'react';
import { useMotionPreferences } from '../../hooks/useMotionPreferences';
import { useDownloadStore } from '../../stores/useDownloadStore';
import { drawSmoothSpeedWaveform } from '../../utils/waveformCanvas';

export interface SpeedChartCanvasProps {
  readonly history: readonly number[];
  readonly currentSpeedBps: number;
  readonly height?: number;
}

export const SpeedChartCanvas: React.FC<SpeedChartCanvasProps> = ({
  history,
  currentSpeedBps,
  height = 92,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const peakRef = useRef<number>(512 * 1024);
  const theme = useDownloadStore((s) => s.theme);
  const { shouldAnimate } = useMotionPreferences();

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    drawSmoothSpeedWaveform(canvas, {
      history,
      currentSpeedBps,
      peakRef,
      height,
      showPeakLabel: true,
      showGlowTip: true,
      animated: shouldAnimate,
    });
  }, [history, currentSpeedBps, height, theme, shouldAnimate]);

  return (
    <canvas
      ref={canvasRef}
      style={{
        width: '100%',
        height: `${height}px`,
        display: 'block',
        borderRadius: '6px',
      }}
    />
  );
};
