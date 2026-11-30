import type { UIMessage } from 'ai';
import type { ReactNode } from 'react';

import { ActivityPanel } from './activity-panel';
import { ActivitySelectionContext, useActivitySelectionState } from './activity-selection';

type ChatActivityLayoutProps = { messages: UIMessage[]; children: ReactNode };

/*
 * The chat column with the tool-call panel on its right. On wide screens the panel
 * takes its own column so the transcript narrows instead of being covered; on narrow
 * screens it slides over the chat from the right edge.
 */
export function ChatActivityLayout({ messages, children }: ChatActivityLayoutProps) {
  const selection = useActivitySelectionState();

  return (
    <ActivitySelectionContext.Provider value={selection}>
      <div className="relative flex min-h-0 min-w-0 flex-1">
        <div className="flex min-h-0 min-w-0 flex-1 flex-col">{children}</div>

        <ActivityPanel messages={messages} />
      </div>
    </ActivitySelectionContext.Provider>
  );
}
