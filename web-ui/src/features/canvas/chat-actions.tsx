import { PenTool } from 'lucide-react';

import { canvasUrl } from './api';
import { useProjectApi } from '@/features/projects/project-api';

/** Opens the chat's canvas in a new window; shown among the chat actions once the chat has a drawing. */
export function CanvasLink({ sessionId }: { sessionId: string }) {
  const { project } = useProjectApi();

  const url = canvasUrl(sessionId, project?.id);

  return (
    <a href={url} target="_blank" rel="noreferrer"
      aria-label="Open canvas in a new window" title="Open canvas in a new window"
      onClick={(event) => {
        event.currentTarget.href = url + (event.detail === 0 ? '&motion=none' : '');
      }}
      className="inline-flex size-11 items-center justify-center rounded-lg border border-border bg-background text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring">
      <PenTool aria-hidden="true" className="size-4" />
    </a>
  );
}
