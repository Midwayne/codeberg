import { ExternalLink } from 'lucide-react';

import { CopyButton } from '../components/ui';

/** Download progress with its percentage; the bar is decorative next to the number. */
export function UpdateProgress({ value }: { value: number }) {
  const percent = Math.round(Math.min(Math.max(value, 0), 1) * 100);

  return (
    <div className="flex items-center gap-3">
      <div role="progressbar" aria-label="Download progress" aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}
        className="h-1.5 min-w-0 flex-1 overflow-hidden rounded-full bg-muted">
        <div className="h-full rounded-full bg-primary transition-[width] duration-300 motion-reduce:transition-none"
          style={{ width: `${percent}%` }} />
      </div>
      <span className="w-10 text-right text-xs tabular-nums text-muted-foreground">{percent}%</span>
    </div>
  );
}

/** The terminal command for installs that update by hand. */
export function UpdateCommand({ command }: { command: string }) {
  return (
    <div className="flex min-w-0 items-center gap-1 rounded-lg border border-border bg-card pl-3">
      <code className="min-w-0 flex-1 overflow-x-auto whitespace-nowrap py-2 font-mono text-xs">{command}</code>
      <CopyButton text={command} label="Copy command" />
    </div>
  );
}

export function ReleaseNotesLink({ href, version }: { href: string; version?: string }) {
  return (
    <a href={href} target="_blank" rel="noopener noreferrer"
      className="-mx-2 inline-flex min-h-11 items-center gap-1.5 rounded-lg px-2 text-sm text-muted-foreground underline-offset-4 hover:text-foreground hover:underline md:min-h-9">
      {version ? `What’s new in ${version}` : 'Release notes'}
      <ExternalLink aria-hidden="true" className="size-3.5" />
    </a>
  );
}
