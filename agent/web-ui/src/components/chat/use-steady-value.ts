import { useEffect, useRef, useState } from 'react';

export type SteadyState<T> = { value: T; key: string; shownAt: number };

export type SteadyStep<T> = { state: SteadyState<T>; wakeIn?: number };

/*
 * Keep a shown value on screen for at least `holdMs` before the next one replaces it.
 * Values that arrive and leave inside the hold are skipped, so a fast chain of tool
 * calls settles on the latest label instead of flickering through each one.
 */
export function steadyStep<T>(state: SteadyState<T>, value: T, key: string, now: number, holdMs: number): SteadyStep<T> {
  if (key === state.key) return { state };

  const wait = state.shownAt + holdMs - now;
  if (wait > 0) return { state, wakeIn: wait };

  return { state: { value, key, shownAt: now } };
}

/* `key` identifies the value; a new key waits out the current hold before it shows. */
export function useSteadyValue<T>(value: T, key: string, holdMs: number): T {
  const [state, setState] = useState<SteadyState<T>>(() => ({ value, key, shownAt: Date.now() }));

  const latest = useRef({ value, key });
  latest.current = { value, key };

  useEffect(() => {
    const step = steadyStep(state, value, key, Date.now(), holdMs);

    if (step.wakeIn === undefined) {
      if (step.state !== state) setState(step.state);
      return;
    }

    const timer = window.setTimeout(() => {
      setState({ ...latest.current, shownAt: Date.now() });
    }, step.wakeIn);

    return () => window.clearTimeout(timer);
  }, [state, value, key, holdMs]);

  return state.value;
}
