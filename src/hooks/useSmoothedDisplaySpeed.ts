import { useEffect, useRef, useState } from 'react';

/**
 * Smooths incoming download speed updates using frame-rate-independent
 * exponential interpolation so numeric speed readouts roll fluidly without jitter.
 */
export function useSmoothedDisplaySpeed(targetBps: number, enabled: boolean): number {
  const safeTarget = Number.isFinite(targetBps) && targetBps > 0 ? targetBps : 0;
  const [displayBps, setDisplayBps] = useState<number>(safeTarget);
  const currentRef = useRef<number>(safeTarget);
  const targetRef = useRef<number>(safeTarget);
  const rafRef = useRef<number | null>(null);
  const lastFrameRef = useRef<number>(0);

  targetRef.current = safeTarget;

  useEffect(() => {
    const cancelPending = () => {
      if (rafRef.current !== null) {
        window.cancelAnimationFrame(rafRef.current);
        rafRef.current = null;
      }
      lastFrameRef.current = 0;
    };

    if (!enabled || (typeof document !== 'undefined' && document.hidden)) {
      cancelPending();
      currentRef.current = safeTarget;
      setDisplayBps(safeTarget);
      return;
    }

    if (typeof window === 'undefined' || typeof window.requestAnimationFrame !== 'function') {
      currentRef.current = safeTarget;
      setDisplayBps(safeTarget);
      return;
    }

    const step = (now: number) => {
      const target = targetRef.current;
      const cur = currentRef.current;
      const dt = lastFrameRef.current > 0 ? Math.min(0.1, (now - lastFrameRef.current) / 1000) : 0.016;
      lastFrameRef.current = now;

      const diff = target - cur;
      const settleThreshold = target === 0 ? 256 : Math.max(256, target * 0.008);

      if (Math.abs(diff) <= settleThreshold) {
        currentRef.current = target;
        setDisplayBps(target);
        rafRef.current = null;
        lastFrameRef.current = 0;
        return;
      }

      const blend = 1 - Math.exp(-dt * 7.5);
      const next = cur + diff * blend;
      currentRef.current = next;
      setDisplayBps(Math.round(next));
      rafRef.current = window.requestAnimationFrame(step);
    };

    if (rafRef.current === null && Math.abs(targetRef.current - currentRef.current) > 128) {
      rafRef.current = window.requestAnimationFrame(step);
    }

    return cancelPending;
  }, [safeTarget, enabled]);

  return enabled ? displayBps : safeTarget;
}
