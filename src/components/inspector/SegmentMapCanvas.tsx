import React, { useEffect, useRef, useState } from 'react';
import type { SegmentSnapshot, TaskStatus } from '../../ipc/types';
import { useDownloadStore } from '../../stores/useDownloadStore';

export interface SegmentMapCanvasProps {
  readonly totalBytes: number;
  readonly downloadedBytes: number;
  readonly status: TaskStatus;
  readonly segments: readonly SegmentSnapshot[];
  readonly variant?: 'grid' | 'mini';
  readonly height?: number;
}

const SegmentMapCanvasInner: React.FC<SegmentMapCanvasProps> = ({
  totalBytes,
  downloadedBytes,
  status,
  segments,
  variant = 'grid',
  height,
}) => {
  const theme = useDownloadStore((s) => s.theme);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [size, setSize] = useState<{ w: number; h: number }>({
    w: 240,
    h: variant === 'mini' ? (height ?? 10) : (height ?? 92),
  });

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;

    const updateSize = () => {
      const rect = canvas.getBoundingClientRect();
      const nextW = Math.max(40, Math.floor(rect.width));
      const nextH = Math.max(8, Math.floor(height ?? rect.height));
      setSize((prev) => (prev.w === nextW && prev.h === nextH ? prev : { w: nextW, h: nextH }));
    };

    updateSize();

    if (typeof ResizeObserver !== 'undefined') {
      const ro = new ResizeObserver((entries) => {
        for (const entry of entries) {
          const nextW = Math.max(40, Math.floor(entry.contentRect.width));
          const nextH = Math.max(8, Math.floor(height ?? entry.contentRect.height));
          setSize((prev) => (prev.w === nextW && prev.h === nextH ? prev : { w: nextW, h: nextH }));
        }
      });
      ro.observe(canvas);
      return () => ro.disconnect();
    }
    return undefined;
  }, [height]);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const dpr = window.devicePixelRatio || 1;
    const { w, h } = size;

    if (canvas.width !== w * dpr || canvas.height !== h * dpr) {
      canvas.width = w * dpr;
      canvas.height = h * dpr;
    }

    const ctx = canvas.getContext('2d');
    if (!ctx) return;
    ctx.save();
    ctx.scale(dpr, dpr);
    ctx.clearRect(0, 0, w, h);

    const cs = getComputedStyle(document.documentElement);
    const emptyColor = cs.getPropertyValue('--progress-track-bg').trim() || 'rgba(148, 163, 184, 0.14)';
    const accentPrimary = cs.getPropertyValue('--accent-primary').trim() || '#0A84FF';
    const completedGreen = cs.getPropertyValue('--status-success').trim() || '#30D158';
    const doneColor = status === 'completed' ? completedGreen : accentPrimary;
    const headColor =
      cs.getPropertyValue('--kinetic-beam-to').trim() ||
      cs.getPropertyValue('--accent-text').trim() ||
      '#64D2FF';
    const stealColor = cs.getPropertyValue('--status-bt').trim() || '#BF5AF2';
    const warnColor = cs.getPropertyValue('--status-warning').trim() || '#FF9F0A';

    if (variant === 'mini') {
      ctx.fillStyle = emptyColor;
      ctx.fillRect(0, 0, w, h);

      if (status === 'completed' || (totalBytes > 0 && downloadedBytes >= totalBytes)) {
        ctx.fillStyle = completedGreen;
        ctx.fillRect(0, 0, w, h);
        ctx.restore();
        return;
      }

      if (totalBytes > 0 && segments.length > 0) {
        for (const seg of segments) {
          const xStart = (seg.startOffset / totalBytes) * w;
          const xCur = (seg.currentOffset / totalBytes) * w;
          const fillW = Math.max(0, xCur - xStart);
          if (fillW > 0.3) {
            ctx.fillStyle = seg.state === 'backingOff' ? warnColor : doneColor;
            ctx.fillRect(xStart, 0, fillW, h);
          }
          if (seg.state === 'downloading' || seg.state === 'stealing') {
            ctx.fillStyle = seg.state === 'stealing' ? stealColor : '#ffffff';
            ctx.fillRect(Math.min(w - 2, xCur), 0, 2, h);
          }
        }
      } else if (totalBytes > 0) {
        const ratio = Math.min(1, downloadedBytes / totalBytes);
        ctx.fillStyle = doneColor;
        ctx.fillRect(0, 0, w * ratio, h);
      }
      ctx.restore();
      return;
    }

    const cellSize = 10;
    const gap = 3;
    const cols = Math.max(12, Math.floor((w + gap) / (cellSize + gap)));
    const rows = Math.max(3, Math.floor((h + gap) / (cellSize + gap)));
    const totalBlocks = cols * rows;

    const headBlocks = new Map<number, 'active' | 'steal' | 'backoff'>();
    if (totalBytes > 0 && status !== 'completed') {
      for (const seg of segments) {
        if (
          seg.state === 'downloading' ||
          seg.state === 'stealing' ||
          seg.state === 'backingOff'
        ) {
          const bIdx = Math.min(
            totalBlocks - 1,
            Math.floor((seg.currentOffset / totalBytes) * totalBlocks),
          );
          const kind =
            seg.state === 'backingOff'
              ? 'backoff'
              : seg.state === 'stealing'
                ? 'steal'
                : 'active';
          headBlocks.set(bIdx, kind);
        }
      }
    }

    for (let i = 0; i < totalBlocks; i++) {
      const col = i % cols;
      const row = Math.floor(i / cols);
      const x = col * (cellSize + gap);
      const y = row * (cellSize + gap);

      let fillRatio = 0;
      if (status === 'completed' || (totalBytes > 0 && downloadedBytes >= totalBytes)) {
        fillRatio = 1;
      } else if (totalBytes > 0 && segments.length > 0) {
        const blockByteStart = (i / totalBlocks) * totalBytes;
        const blockByteEnd = ((i + 1) / totalBlocks) * totalBytes;
        const blockLen = Math.max(1, blockByteEnd - blockByteStart);
        let covered = 0;
        for (const seg of segments) {
          const ovStart = Math.max(blockByteStart, seg.startOffset);
          const ovEnd = Math.min(blockByteEnd, seg.currentOffset);
          if (ovEnd > ovStart) {
            covered += ovEnd - ovStart;
          }
        }
        fillRatio = Math.min(1, covered / blockLen);
      }

      const headKind = headBlocks.get(i);
      if (headKind === 'backoff') {
        ctx.fillStyle = warnColor;
      } else if (headKind === 'steal') {
        ctx.fillStyle = stealColor;
      } else if (headKind === 'active') {
        ctx.fillStyle = headColor;
      } else if (fillRatio >= 0.85) {
        ctx.fillStyle = completedGreen;
      } else if (fillRatio > 0.08) {
        ctx.fillStyle = doneColor;
      } else {
        ctx.fillStyle = emptyColor;
      }

      ctx.beginPath();
      ctx.roundRect(x, y, cellSize, cellSize, 2);
      ctx.fill();
    }

    ctx.restore();
  }, [size, totalBytes, downloadedBytes, status, segments, variant, theme]);

  return (
    <canvas
      ref={canvasRef}
      style={{
        width: '100%',
        height: variant === 'mini' ? `${height ?? 10}px` : `${height ?? 92}px`,
        display: 'block',
        borderRadius: variant === 'mini' ? '4px' : '6px',
      }}
    />
  );
};

export const SegmentMapCanvas = React.memo(SegmentMapCanvasInner);
