import type { UIMessage } from 'ai';
import { useMemo, type ReactNode } from 'react';

import { ActivityPanel } from './activity-panel';
import { ActivitySelectionContext, useActivitySelectionState } from './activity-selection';
import { SourcePanel } from '@/features/chat/sources/source-panel';
import { SourceSelectionContext, openedInside, useSourceSelectionState } from '@/features/chat/sources/source-selection';

type ChatActivityLayoutProps = { messages: UIMessage[]; children: ReactNode };

/*
 * The chat column with one side panel on its right: a reply's activity or a cited
 * file. On wide screens the panel takes its own column so the transcript narrows
 * instead of being covered; on narrow screens it slides over the chat from the right.
 */
export function ChatActivityLayout({ messages, children }: ChatActivityLayoutProps) {
  const { activity, source } = useSidePanels();

  return (
    <ActivitySelectionContext.Provider value={activity}>
      <SourceSelectionContext.Provider value={source}>
        <div className="relative flex min-h-0 min-w-0 flex-1">
          <div className="flex min-h-0 min-w-0 flex-1 flex-col">{children}</div>

          {source.citation && <SourcePanel />}

          <ActivityPanel messages={messages} hidden={Boolean(source.citation)} />
        </div>
      </SourceSelectionContext.Provider>
    </ActivitySelectionContext.Provider>
  );
}

/*
 * The two panels share one slot. A citation from the transcript replaces the Activity panel; one
 * from inside it (a subagent's answer) covers it instead, so closing the source returns to the
 * same expanded rows and scroll position, with focus back on the chip that opened it.
 */
function useSidePanels() {
  const activityState = useActivitySelectionState();
  const sourceState = useSourceSelectionState();

  const activity = useMemo(() => ({
    ...activityState,
    toggle: (key: string, opener?: HTMLElement) => {
      sourceState.close({ restoreFocus: false });
      activityState.toggle(key, opener);
    },
  }), [activityState, sourceState]);

  const source = useMemo(() => ({
    ...sourceState,
    open: (...args: Parameters<typeof sourceState.open>) => {
      const panel = document.getElementById(activityState.panelId);

      if (!openedInside(args[1], panel)) activityState.close({ restoreFocus: false });

      sourceState.open(...args);
    },
  }), [activityState, sourceState]);

  return { activity, source };
}
