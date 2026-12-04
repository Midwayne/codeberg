import { ChevronRight } from 'lucide-react';
import { useId, useState, type ReactNode } from 'react';

import './reveal.css';

type RevealProps = { label?: string; defaultOpen?: boolean; children: ReactNode };

/* Detail that stays folded away until the reader asks for it. Closed content
   stays in the page but is inert, so keyboards and screen readers skip it. */
export function Reveal({ label = 'Details', defaultOpen = false, children }: RevealProps) {
  const [open, setOpen] = useState(defaultOpen);
  const id = useId();

  return (
    <div className="reveal" data-open={open || undefined}>
      <button
        type="button"
        aria-expanded={open}
        aria-controls={id}
        onClick={() => setOpen((value) => !value)}
        className="reveal-trigger"
      >
        <ChevronRight aria-hidden="true" className="reveal-chevron" />
        {label}
      </button>

      <div id={id} className="reveal-body" inert={!open}>
        <div className="reveal-inner">{children}</div>
      </div>
    </div>
  );
}
