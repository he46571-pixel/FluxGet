import { useEffect, useState } from 'react';
import type { MotionIntensity } from '../ipc/types';
import { useDownloadStore } from '../stores/useDownloadStore';

export interface MotionPreferencesState {
  readonly motionIntensity: MotionIntensity;
  readonly prefersSystemReduced: boolean;
  readonly effectiveMotion: MotionIntensity;
  readonly shouldAnimate: boolean;
  readonly shouldWaveProgress: boolean;
}

export function useMotionPreferences(): MotionPreferencesState {
  const motionIntensity = useDownloadStore((s) => s.motionIntensity);
  const [prefersSystemReduced, setPrefersSystemReduced] = useState<boolean>(() =>
    typeof window !== 'undefined' && typeof window.matchMedia === 'function'
      ? window.matchMedia('(prefers-reduced-motion: reduce)').matches
      : false,
  );

  useEffect(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
      return undefined;
    }
    const mq = window.matchMedia('(prefers-reduced-motion: reduce)');
    const onChange = (ev: MediaQueryListEvent) => setPrefersSystemReduced(ev.matches);
    mq.addEventListener('change', onChange);
    return () => mq.removeEventListener('change', onChange);
  }, []);

  const effectiveMotion: MotionIntensity =
    prefersSystemReduced || motionIntensity === 'reduced' ? 'reduced' : motionIntensity;

  return {
    motionIntensity,
    prefersSystemReduced,
    effectiveMotion,
    shouldAnimate: effectiveMotion !== 'reduced',
    shouldWaveProgress: effectiveMotion === 'full' || effectiveMotion === 'balanced',
  };
}
