import { AlertTriangle, CheckCircle2, CircleArrowUp, Info, Loader2 } from 'lucide-react';

import type { UpdateStatus } from '@agent/core/update/types.js';
import { buttonClass } from '../components/button-styles';
import { APP_VERSION } from '../whats-new/version';
import { canCheck, describeUpdate, type UpdateTone } from './copy';
import { ReleaseNotesLink, UpdateCommand, UpdateProgress } from './update-parts';
import { useUpdate, type UseUpdate } from './use-update';

export function UpdatesPanel() {
  return <UpdatesPanelView {...useUpdate()} />;
}

/** Settings → Updates: the installed version, the launcher's progress, and what to do next. */
export function UpdatesPanelView({ snapshot, check, restart }: UseUpdate) {
  const { status, error, checking } = snapshot;
  const copy = describeUpdate(status, APP_VERSION);

  return (
    <section className="space-y-6" aria-labelledby="updates-settings-heading">
      <div className="space-y-2">
        <h2 id="updates-settings-heading" className="settings-panel-heading text-lg font-semibold">Updates</h2>
        <p className="max-w-prose text-sm leading-6 text-muted-foreground">
          Codeberg looks for new versions when it starts and every few hours, and downloads them in the
          background. Nothing changes until you restart.
        </p>
      </div>

      <div className="max-w-2xl space-y-4 rounded-xl border border-border p-4">
        <div className="flex items-start gap-3">
          <ToneIcon tone={copy.tone} />
          <div className="min-w-0 flex-1 space-y-1">
            <p role="status" className="text-sm font-medium">{copy.title}</p>
            {copy.detail && <p className="text-xs leading-5 text-muted-foreground">{copy.detail}</p>}
          </div>
        </div>

        {status?.state === 'downloading' && <UpdateProgress value={status.progress ?? 0} />}
        {status?.state === 'available' && status.command && <UpdateCommand command={status.command} />}

        <UpdateActions status={status} checking={checking} check={check} restart={restart} />
      </div>

      {error && <p role="alert" className="max-w-prose text-xs leading-5 text-destructive">{error}</p>}

      <VersionFacts status={status} />
    </section>
  );
}

type UpdateActionsProps = Pick<UseUpdate, 'check' | 'restart'> & { status?: UpdateStatus; checking: boolean };

function UpdateActions({ status, checking, check, restart }: UpdateActionsProps) {
  const ready = status?.state === 'ready';
  const notes = status?.state === 'ready' || status?.state === 'available' || status?.state === 'downloading';

  if (!ready && !notes && !canCheck(status)) return null;

  return (
    <div className="flex flex-wrap items-center gap-2">
      {ready && (
        <button type="button" onClick={() => void restart()}
          className={`${buttonClass} border-transparent bg-primary font-medium text-primary-foreground hover:bg-primary/90`}>
          Restart now
        </button>
      )}
      {canCheck(status) && (
        <button type="button" onClick={() => void check()} disabled={checking} className={buttonClass}>
          {checking ? 'Checking…' : status?.state === 'error' ? 'Try again' : 'Check for updates'}
        </button>
      )}
      {notes && status?.notesUrl && <ReleaseNotesLink href={status.notesUrl} version={status.latest} />}
    </div>
  );
}

function VersionFacts({ status }: { status?: UpdateStatus }) {
  const latest = status?.latest && status.latest !== status.current ? status.latest : undefined;

  return (
    <dl className="grid max-w-2xl grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm">
      <dt className="text-muted-foreground">Installed version</dt>
      <dd className="font-mono text-xs leading-5 tabular-nums">{status?.current || APP_VERSION}</dd>
      {latest && (
        <>
          <dt className="text-muted-foreground">Newest version</dt>
          <dd className="font-mono text-xs leading-5 tabular-nums">{latest}</dd>
        </>
      )}
    </dl>
  );
}

function ToneIcon({ tone }: { tone: UpdateTone }) {
  const className = 'mt-0.5 size-4 shrink-0';

  switch (tone) {
    case 'busy':
      return <Loader2 aria-hidden="true" className={`${className} animate-spin text-muted-foreground motion-reduce:animate-none`} />;
    case 'ok':
      return <CheckCircle2 aria-hidden="true" className={`${className} text-emerald-500`} />;
    case 'action':
      return <CircleArrowUp aria-hidden="true" className={`${className} text-primary`} />;
    case 'error':
      return <AlertTriangle aria-hidden="true" className={`${className} text-destructive`} />;
    case 'muted':
      return <Info aria-hidden="true" className={`${className} text-muted-foreground`} />;
    default:
      return tone satisfies never;
  }
}
