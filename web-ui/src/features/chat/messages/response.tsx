import { lazy, Suspense } from 'react';

import { cn } from '@/shared/utils/utils';

// markdown.tsx statically imports streamdown, which pulls in shiki + mermaid
// (the bulk of the bundle). Load it lazily so the initial app shell stays
// small; until the chunk arrives, show the raw text (readable, no flicker to
// blank). After the first load it renders inline.
const Markdown = lazy(() => import('./markdown'));

/**
 * Streaming-aware markdown. Streamdown (the engine behind ai-elements'
 * `<Response>`) tolerates incomplete markdown mid-stream and highlights code
 * via shiki, so partial tokens never flicker as broken syntax. Inline agent
 * citations (`[path:12-40]`) render as numbered hover chips instead of full
 * paths (see markdown.tsx).
 */
type ResponseProps = { children: string; className?: string; interactive?: boolean; streaming?: boolean };

export function Response({ children, className, interactive, streaming }: ResponseProps) {
  return (
    <Suspense
      fallback={
        <div className={cn('answer-text space-y-3 text-base leading-normal break-words whitespace-pre-wrap', className)}>
          {children}
        </div>
      }
    >
      <Markdown
        interactive={interactive}
        streaming={streaming}
        className={cn(
          'answer-text space-y-3 text-base leading-normal break-words',
          '[&_pre]:my-0 [&_code]:text-[0.85em]',
          className,
        )}
      >
        {children}
      </Markdown>
    </Suspense>
  );
}
