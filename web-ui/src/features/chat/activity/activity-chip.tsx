import { getToolName } from 'ai';
import { PanelRight, Wrench } from 'lucide-react';

import { useActivitySelection } from './activity-selection';
import { detachedSubagents, isSubagentActivity, settled, type DetachedSubagents } from '@/features/chat/tools/background-subagents';
import { useSubagentProgress } from '@/features/chat/tools/detached-subagent-run';
import { cn } from '@/shared/utils/utils';
import type { AnyPart, ToolView } from '@/features/chat/messages/message';

export function isToolPart(part: AnyPart): boolean {
  return part.type === 'dynamic-tool' || part.type.startsWith('tool-');
}

export type ActivitySummary = { title: string; running: boolean };

/* "3 tool calls · 2 subagent runs · 1 reasoning trace", and whether any call is still running. */
export function activitySummary(parts: AnyPart[]): ActivitySummary {
  const tools = parts.filter(isToolPart) as ToolView[];
  const subagentRuns = tools.filter(isSubagentPart).length;
  const reasoningCount = parts.length - tools.length;

  const title = [
    countLabel(tools.length - subagentRuns, 'tool call'),
    countLabel(subagentRuns, 'subagent run'),
    countLabel(reasoningCount, 'reasoning trace'),
  ]
    .filter(Boolean)
    .join(' · ');

  const running = tools.some(isRunning);

  return { title, running };
}

/* Subagent progress streams as preliminary output, so "output-available" alone is not done. */
export function isRunning(part: ToolView): boolean {
  if (part.state === 'output-error') return false;

  return part.state !== 'output-available' || (part as { preliminary?: boolean }).preliminary === true;
}

function toolName(part: ToolView): string {
  return getToolName(part as Parameters<typeof getToolName>[0]);
}

function isSubagentPart(part: ToolView): boolean {
  return isSubagentActivity(toolName(part), part);
}

function countLabel(count: number, noun: string): string {
  return count ? `${count} ${noun}${count === 1 ? '' : 's'}` : '';
}

type ActivityChipProps = { parts: AnyPart[]; activityKey: string };

/** One line in the reply; the calls themselves open in the side panel. */
export function ActivityChip({ parts, activityKey }: ActivityChipProps) {
  const { panelId, openKey, toggle } = useActivitySelection();
  const { title, running } = activitySummary(parts);
  const open = openKey === activityKey;

  const background = (parts.filter(isToolPart) as ToolView[]).flatMap((part) => detachedSubagents(toolName(part), part) ?? []);

  return (
    <button
      type="button"
      aria-expanded={open}
      aria-controls={open ? panelId : undefined}
      title={open ? 'Hide activity' : 'Show activity'}
      onClick={(event) => toggle(activityKey, event.currentTarget)}
      className={cn(
        'inline-flex max-w-full min-w-0 items-center gap-2 rounded-full border border-border bg-card/40 px-3 py-1 text-xs text-muted-foreground',
        'transition-colors hover:bg-accent hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring',
        open && 'border-ring/60 bg-accent text-foreground',
      )}
    >
      <Wrench aria-hidden className="size-3.5 shrink-0" />
      <span className="min-w-0 truncate font-medium">{title}</span>
      {running && <span className="shrink-0">· Running…</span>}
      {!running && background.map((detached) => <BackgroundBadge key={detached.jobId} detached={detached} />)}
      <PanelRight aria-hidden className="size-3.5 shrink-0" />
    </button>
  );
}

/* Background subagents outlive the tool call that started them; say so until their job settles. */
function BackgroundBadge({ detached }: { detached: DetachedSubagents }) {
  const progress = useSubagentProgress(detached.chatId, detached.jobId);

  return settled(progress) ? null : <span className="shrink-0">· In background</span>;
}
