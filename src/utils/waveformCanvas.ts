import { formatSpeed } from './format';

export interface DrawWaveformOptions {
  readonly history: readonly number[];
  readonly currentSpeedBps: number;
  readonly peakRef?: { current: number };
  readonly height: number;
  readonly showPeakLabel?: boolean;
  readonly showGlowTip?: boolean;
  readonly animated?: boolean;
}

/**
 * Renders a smooth quadratic-Bezier speed curve with theme-aware CSS token styling
 * and damped peak Y-axis scaling onto the supplied `<canvas>`.
 */
export function drawSmoothSpeedWaveform(
  canvas: HTMLCanvasElement,
  options: DrawWaveformOptions,
): void {
  const {
    history,
    currentSpeedBps,
    peakRef,
    height,
    showPeakLabel = true,
    showGlowTip = true,
    animated = true,
  } = options;

  const dpr = typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1;
  const rect = canvas.getBoundingClientRect();
  const w = Math.max(80, Math.floor(rect.width));
  const h = Math.max(36, Math.floor(height));

  if (canvas.width !== w * dpr || canvas.height !== h * dpr) {
    canvas.width = w * dpr;
    canvas.height = h * dpr;
  }

  const ctx = canvas.getContext('2d');
  if (!ctx) return;

  ctx.save();
  ctx.scale(dpr, dpr);
  ctx.clearRect(0, 0, w, h);

  const pointsRaw =
    history.length > 0 ? [...history, currentSpeedBps] : [0, 0, currentSpeedBps];
  const minSamples = 20;
  const points =
    pointsRaw.length >= minSamples
      ? pointsRaw
      : [...new Array<number>(minSamples - pointsRaw.length).fill(0), ...pointsRaw];

  const instantPeak = Math.max(512 * 1024, ...points) * 1.12;
  let peak = instantPeak;
  if (peakRef) {
    if (instantPeak >= peakRef.current || peakRef.current <= 0) {
      peakRef.current = peakRef.current <= 0 ? instantPeak : peakRef.current * 0.35 + instantPeak * 0.65;
    } else {
      peakRef.current = peakRef.current * 0.96 + instantPeak * 0.04;
    }
    peak = Math.max(512 * 1024, peakRef.current);
  }

  const cs = getComputedStyle(document.documentElement);
  const strokeColor = cs.getPropertyValue('--kinetic-wave-stroke').trim() || '#0A84FF';
  const fillStart = cs.getPropertyValue('--kinetic-wave-fill-start').trim() || 'rgba(10, 132, 255, 0.28)';
  const fillEnd = cs.getPropertyValue('--kinetic-wave-fill-end').trim() || 'rgba(10, 132, 255, 0.01)';
  const gridColor = cs.getPropertyValue('--kinetic-grid-line').trim() || 'rgba(148, 163, 184, 0.1)';
  const textColor = cs.getPropertyValue('--text-muted').trim() || 'rgba(161, 161, 170, 0.8)';

  // Subtle horizontal reference grid lines
  ctx.strokeStyle = gridColor;
  ctx.lineWidth = 1;
  for (const frac of [0.28, 0.55, 0.8]) {
    const y = Math.round(h * frac) + 0.5;
    ctx.beginPath();
    ctx.moveTo(0, y);
    ctx.lineTo(w, y);
    ctx.stroke();
  }

  const padTop = 8;
  const padBottom = 5;
  const padRight = showGlowTip ? 6 : 0;
  const usableH = Math.max(12, h - padTop - padBottom);
  const drawW = Math.max(20, w - padRight);
  const stepX = points.length > 1 ? drawW / (points.length - 1) : drawW;

  const coords = points.map((val, idx) => ({
    x: idx * stepX,
    y: padTop + usableH * (1 - Math.min(1, Math.max(0, val) / peak)),
  }));

  const traceSmoothCurve = () => {
    if (coords.length === 0) return;
    ctx.moveTo(coords[0].x, coords[0].y);
    if (coords.length === 1) return;
    for (let i = 1; i < coords.length - 1; i++) {
      const xc = (coords[i].x + coords[i + 1].x) * 0.5;
      const yc = (coords[i].y + coords[i + 1].y) * 0.5;
      ctx.quadraticCurveTo(coords[i].x, coords[i].y, xc, yc);
    }
    const last = coords[coords.length - 1];
    ctx.lineTo(last.x, last.y);
  };

  // Area fill under Bezier curve
  ctx.beginPath();
  traceSmoothCurve();
  const lastPt = coords[coords.length - 1];
  ctx.lineTo(lastPt.x, h);
  ctx.lineTo(coords[0].x, h);
  ctx.closePath();
  const grad = ctx.createLinearGradient(0, padTop, 0, h);
  grad.addColorStop(0, fillStart);
  grad.addColorStop(1, fillEnd);
  ctx.fillStyle = grad;
  ctx.fill();

  // Soft outer glow + crisp primary stroke
  ctx.save();
  ctx.beginPath();
  traceSmoothCurve();
  ctx.strokeStyle = strokeColor;
  ctx.lineWidth = 2;
  ctx.lineCap = 'round';
  ctx.lineJoin = 'round';
  if (animated && currentSpeedBps > 0) {
    ctx.shadowColor = strokeColor;
    ctx.shadowBlur = 7;
  }
  ctx.stroke();
  ctx.restore();

  // Luminous active tip dot
  if (showGlowTip && lastPt && currentSpeedBps > 0) {
    if (animated) {
      ctx.save();
      ctx.globalAlpha = 0.28;
      ctx.fillStyle = strokeColor;
      ctx.beginPath();
      ctx.arc(lastPt.x, lastPt.y, 6.5, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    }

    ctx.fillStyle = '#ffffff';
    ctx.strokeStyle = strokeColor;
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.arc(lastPt.x, lastPt.y, 3.2, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
  }

  if (showPeakLabel) {
    ctx.fillStyle = textColor;
    ctx.font = '10.5px -apple-system, BlinkMacSystemFont, "SF Pro Text", sans-serif';
    ctx.fillText(`峰值 ${formatSpeed(peak / 1.12)}`, 6, 13);
  }

  ctx.restore();
}
