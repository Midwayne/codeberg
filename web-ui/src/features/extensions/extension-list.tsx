import { BookOpen } from 'lucide-react';
import type { ReactNode } from 'react';

import { Toggle } from '@/features/learning/settings/learning-controls';

/** Where each configured MCP server or skill is defined, as Settings names it. */
export const SCOPES: Record<string, string> = {
  project: 'This project',
  global: 'All projects',
  repository: 'Repository file',
};

type ToggleRow = { name: string; enabled?: boolean; summary: string };

type ToggleListProps = {
  label: string;
  rows: ToggleRow[];
  pending: string[];
  onToggle: (name: string, enabled: boolean) => void;
};

/** Configured MCP servers or skills, each with a switch for the selected project. */
export function ToggleList({ label, rows, pending, onToggle }: ToggleListProps) {
  return (
    <ul aria-label={label} className="divide-y divide-border rounded-lg border border-border px-4">
      {rows.map((row) => (
        <li key={row.name}>
          <Toggle
            small
            label={row.name}
            description={row.summary}
            checked={row.enabled !== false}
            disabled={pending.includes(row.name)}
            onChange={(enabled) => onToggle(row.name, enabled)}
          />
        </li>
      ))}
    </ul>
  );
}

export function EmptyList({ children, status = false }: { children: ReactNode; status?: boolean }) {
  return (
    <p
      role={status ? 'status' : undefined}
      className="rounded-lg border border-dashed border-border px-4 py-6 text-center text-sm text-muted-foreground"
    >
      {children}
    </p>
  );
}

type GuideLinkProps = { href: string; label: string; children: ReactNode };

/** The panel's footer: how to add more, with a link to the guide. */
export function GuideLink({ href, label, children }: GuideLinkProps) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-3 border-t border-border pt-5 text-sm">
      <p className="max-w-prose text-muted-foreground">{children}</p>
      <a
        href={href}
        className="inline-flex min-h-11 items-center gap-2 rounded-lg border border-border px-3 hover:bg-accent md:min-h-9"
      >
        <BookOpen aria-hidden="true" className="size-4" />
        {label}
      </a>
    </div>
  );
}
