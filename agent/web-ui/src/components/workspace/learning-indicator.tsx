import { Brain } from 'lucide-react';

import './learning-indicator.css';

const DESCRIPTION = 'Updating knowledge and learning data';

/**
 * While background learning runs, the header shows a tiny pulsing brain
 * instead of words. Hovering names the work, and screen readers hear it.
 */
export function LearningIndicator() {
  return (
    <span role="status" title={DESCRIPTION} className="learning-indicator flex shrink-0 items-center px-1.5">
      <span className="sr-only">{DESCRIPTION}…</span>
      <Brain aria-hidden="true" className="learning-brain" size={16} strokeWidth={1.75} />
    </span>
  );
}
