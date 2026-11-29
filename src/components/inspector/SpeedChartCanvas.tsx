import React, { useEffect, useRef } from 'react';
import { formatSpeed } from '../../utils/format';

interface SpeedChartCanvasProps {
  history: number[];
  currentSpeedBps: number;
  height?: number;
}

export const SpeedChartCanvas: React.FC<SpeedChartCanvasProps> = ({
  history,
  currentSpeedBps,
  height = 92,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const dpr = window.devicePixelRatio || 1;
    const rect = canvas.getBoundingClientRect();
    const w = Math.max(80, Math.floor(rect.width));
    const h = Math.max(40, Math.floor(height));

    if (canvas.width !== w * dpr || canvas.height !== h * dpr) {
      canvas.width = w * dpr;
      canvas.height = h * dpr;
    }

    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, w, h);

    const points = history.length > 0 ? [...history, currentSpeedBps] : [0, currentSpeedBps];
    const peak = Math.max(1024 * 512, ...points);

    // Subtle horizontal reference lines
    const isLight = document.documentElement.getAttribute('data-theme') === 'light';
    ctx.strokeStyle = isLight ? 'rgba(15, 23, 42, 0.07)' : 'rgba(148, 163, 184, 0.1)';
    ctx.lineWidth = 1;
    for (const frac of [0.25, 0.5, 0.75]) {
      const y = Math.round(h * frac) + 0.5;
      ctx.beginPath();
      ctx.moveTo(0, y);
      ctx.lineTo(w, y);
      ctx.stroke();
    }

    const padTop = 8;
    const padBottom = 4;
    const usableH = h - padTop - padBottom;
    const stepX = points.length > 1 ? w / (points.length - 1) : w;

    ctx.beginPath();
    points.forEach((val, idx) => {
      const x = idx * stepX;
      const y = padTop + usableH * (1 - Math.min(1, val / peak));
      if (idx === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    });

    const isApple = document.documentElement.getAttribute('data-style') === 'apple';
    const strokeColor = isApple ? '#0A84FF' : '#0ea5e9';
    const gradStart = isApple ? 'rgba(10, 132, 255, 0.32)' : 'rgba(14, 165, 233, 0.28)';
    const gradEnd = isApple ? 'rgba(10, 132, 255, 0.01)' : 'rgba(14, 165, 233, 0.01)';

    // Stroke line
    ctx.strokeStyle = strokeColor;
    ctx.lineWidth = 2;
    ctx.stroke();

    // Fill area below line
    ctx.lineTo(w, h);
    ctx.lineTo(0, h);
    ctx.closePath();
    const grad = ctx.createLinearGradient(0, 0, 0, h);
    grad.addColorStop(0, gradStart);
    grad.addColorStop(1, gradEnd);
    ctx.fillStyle = grad;
    ctx.fill();

    // Peak label
    ctx.fillStyle = isLight ? 'rgba(15, 23, 42, 0.55)' : 'rgba(203, 213, 225, 0.65)';
    ctx.font = '10.5px Inter, sans-serif';
    ctx.fillText(`峰值 ${formatSpeed(peak)}`, 6, 13);

    ctx.restore();
  }, [history, currentSpeedBps, height]);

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
