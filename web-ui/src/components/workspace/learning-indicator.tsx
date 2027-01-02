import { LearningBrain } from './learning-brain';
import './learning-indicator.css';

const DESCRIPTION = 'Learning your preferences';

/**
 * While background learning runs, the header shows a small 3D brain instead
 * of words. The grooves inside it light up from front to back and stay lit;
 * once all are lit they go dark, the brain spins once, and the cycle starts
 * again. Hovering names the work, and screen readers hear it.
 */
export function LearningIndicator() {
  return (
    <span role="status" title={DESCRIPTION} className="learning-indicator flex shrink-0 items-center px-1">
      <span className="sr-only">{DESCRIPTION}…</span>
      <span aria-hidden="true" className="learning-art">
        <LearningBrain />
      </span>
    </span>
  );
}
