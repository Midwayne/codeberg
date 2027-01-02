import { useEffect, useRef, useState, type RefObject } from 'react';
import { Pause, Play } from 'lucide-react';
import { useMediaQuery } from '@/shared/hooks/use-media-query';

/**
 * Diagrams animate only while on screen, never when the system asks for reduced
 * motion, and stop for good once the reader pauses or takes over a control.
 */
export function useAutoplay(ref: RefObject<HTMLElement | null>) {
  const reduced = useMediaQuery('(prefers-reduced-motion: reduce)');
  const visible = useInView(ref);
  const [choice, setChoice] = useState<boolean>();
  const playing = choice ?? !reduced;

  return { playing, running: playing && visible, setPlaying: setChoice };
}

/** Call `tick` every `ms` while `active`, always with the latest closure. */
export function useInterval(tick: () => void, ms: number, active: boolean) {
  const latest = useRef(tick);

  useEffect(() => {
    latest.current = tick;
  });

  useEffect(() => {
    if (!active) return;

    const timer = window.setInterval(() => latest.current(), ms);

    return () => window.clearInterval(timer);
  }, [ms, active]);
}

function useInView(ref: RefObject<HTMLElement | null>): boolean {
  const [visible, setVisible] = useState(false);

  useEffect(() => {
    const element = ref.current;
    if (!element || typeof IntersectionObserver === 'undefined') return;

    const observer = new IntersectionObserver(([entry]) => setVisible(entry?.isIntersecting ?? false), { threshold: 0.25 });
    observer.observe(element);

    return () => observer.disconnect();
  }, [ref]);

  return visible;
}

export function PlayToggle({ playing, onChange }: { playing: boolean; onChange: (playing: boolean) => void }) {
  const Icon = playing ? Pause : Play;

  return (
    <button type="button" onClick={() => onChange(!playing)} aria-label={`${playing ? 'Pause' : 'Play'} animation`}
      title={playing ? 'Pause' : 'Play'} className="docs-play">
      <Icon aria-hidden="true" className="size-3.5" />
    </button>
  );
}
