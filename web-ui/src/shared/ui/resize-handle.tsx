import { useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent } from 'react';

import { cn } from '@/shared/utils/utils';
import { PANELS, dragWidth, keyWidth, loadPanelWidth, savePanelWidth, type PanelName } from './panel-width';

/** The breakpoint from which a panel sits beside the chat, so a handle can resize it. */
type Breakpoint = 'md' | 'lg';

const SHOWN_FROM: Record<Breakpoint, string> = { md: 'md:block', lg: 'lg:block' };

/**
 * A panel's width, remembered in this browser. Spread `style` on the panel, which reads it as
 * `--panel-width`, and `handle` on its <ResizeHandle>.
 */
export function usePanelWidth(panel: PanelName) {
  const size = useWidth(panel);
  const drag = useDrag(panel, size);

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const next = keyWidth(panel, size.live.current, event.key, event.shiftKey);
    if (next === undefined) return;

    event.preventDefault();
    size.commit(next);
  };

  const handle = {
    panel,
    width: size.width,
    ...drag,
    onKeyDown,
    onDoubleClick: () => size.commit(PANELS[panel].initial),
  };

  return { style: { '--panel-width': `${size.width}px` } as CSSProperties, handle };
}

/** The rendered width, plus a ref to the latest one for events that arrive before a render. */
function useWidth(panel: PanelName) {
  const [width, setWidth] = useState(() => loadPanelWidth(panel));
  const live = useRef(width);

  const show = (next: number) => {
    live.current = next;
    setWidth(next);
  };

  const commit = (next: number) => {
    show(next);
    savePanelWidth(panel, next);
  };

  return { width, live, show, commit };
}

/** Pointer handlers that follow a drag and save the width on release. */
function useDrag(panel: PanelName, size: ReturnType<typeof useWidth>) {
  const [dragging, setDragging] = useState(false);
  const start = useRef<{ x: number; width: number } | null>(null);

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;

    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    start.current = { x: event.clientX, width: size.live.current };
    setDragging(true);
  };

  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    if (!start.current) return;

    size.show(dragWidth(panel, start.current.width, start.current.x, event.clientX));
  };

  const onPointerUp = () => {
    if (!start.current) return;

    start.current = null;
    setDragging(false);
    savePanelWidth(panel, size.live.current);
  };

  return { dragging, onPointerDown, onPointerMove, onPointerUp, onPointerCancel: onPointerUp };
}

type ResizeHandleProps = ReturnType<typeof usePanelWidth>['handle'] & {
  label: string;
  from: Breakpoint;
};

/**
 * A vertical splitter on the panel's inner edge. Drag it, use the arrow keys (Shift for bigger
 * steps, Home and End for the limits), or double-click it to restore the default width.
 */
export function ResizeHandle({ panel, width, dragging, label, from, ...events }: ResizeHandleProps) {
  const { min, max, edge } = PANELS[panel];

  return (
    <div
      role="separator"
      aria-orientation="vertical"
      aria-label={label}
      aria-valuenow={width}
      aria-valuemin={min}
      aria-valuemax={max}
      tabIndex={0}
      title="Drag to resize, double-click to reset"
      data-dragging={dragging || undefined}
      {...events}
      className={cn(
        'group absolute inset-y-0 z-10 hidden w-2 cursor-col-resize touch-none select-none outline-none',
        edge === 'end' ? '-right-1' : '-left-1',
        SHOWN_FROM[from],
      )}
    >
      {/* The visible line: hidden at rest, the theme's color while hovered, focused, or dragged. */}
      <span
        aria-hidden="true"
        className="absolute inset-y-0 left-1/2 w-0.5 -translate-x-1/2 bg-transparent transition-colors group-hover:bg-primary/60 group-focus-visible:bg-primary group-data-dragging:bg-primary"
      />
    </div>
  );
}
