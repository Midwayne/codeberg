import { CircleArrowUp } from 'lucide-react';
import { useEffect, useRef } from 'react';

import type { UpdateStatus } from '@agent/core/update/types.js';
import { buttonClass } from '../components/button-styles';
import { Dialog } from '../components/dialog';
import { ReleaseNotesLink, UpdateCommand } from './update-parts';

type UpdateDialogProps = {
  status: UpdateStatus;
  error: string;
  busy: boolean;
  onClose: () => void;
  onRestart: () => void;
};

/** Opened from the header: restart into a downloaded release, or the manual steps. */
export function UpdateDialog({ status, error, busy, onClose, onRestart }: UpdateDialogProps) {
  const primary = useRef<HTMLButtonElement>(null);
  const ready = status.state === 'ready';

  // showModal focuses the first link; start on the main action instead.
  useEffect(() => primary.current?.focus({ preventScroll: true }), []);

  return (
    <Dialog label={ready ? 'Update ready' : 'Update available'} onClose={onClose} preventClose={busy}
      className="m-auto w-[min(30rem,calc(100vw-2rem))]">
      <header className="flex items-start gap-4 px-5 pt-5">
        <span aria-hidden="true" className="grid size-11 shrink-0 place-items-center rounded-xl bg-primary text-primary-foreground">
          <CircleArrowUp className="size-5" />
        </span>
        <div className="min-w-0">
          <h2 className="text-lg font-semibold">{ready ? 'Update ready' : 'Update available'}</h2>
          <p className="mt-1 text-sm leading-6 text-muted-foreground">
            Codeberg {status.latest} {ready ? 'is downloaded and verified.' : 'is out.'} You have {status.current}.
          </p>
        </div>
      </header>

      <div className="space-y-3 px-5 py-4 text-sm leading-6">
        {ready ? <ReadyBody /> : <ManualBody command={status.command} />}
        {error && <p role="alert" className="text-xs leading-5 text-destructive">{error}</p>}
      </div>

      <footer className="flex flex-wrap items-center justify-between gap-3 border-t border-border px-5 py-4">
        {status.notesUrl ? <ReleaseNotesLink href={status.notesUrl} version={status.latest} /> : <span />}
        <div className="flex flex-wrap gap-2">
          {ready && <button type="button" onClick={onClose} disabled={busy} className={buttonClass}>Later</button>}
          <button type="button" ref={primary} onClick={ready ? onRestart : onClose} disabled={busy}
            className={`${buttonClass} border-transparent bg-primary font-medium text-primary-foreground hover:bg-primary/90`}>
            {!ready ? 'Close' : busy ? 'Restarting…' : 'Restart now'}
          </button>
        </div>
      </footer>
    </Dialog>
  );
}

function ReadyBody() {
  return (
    <>
      <p>Restart to start using it — it takes a few seconds and this page reloads by itself. Your chats, projects, and settings are kept.</p>
      <p className="text-xs leading-5 text-muted-foreground">
        Restarting stops any answer that is still being written. Choose Later and it starts the next time you open Codeberg.
      </p>
    </>
  );
}

function ManualBody({ command }: { command?: string }) {
  return (
    <ol className="list-decimal space-y-2 pl-5">
      <li>Stop Codeberg with Ctrl+C in the terminal where it runs.</li>
      <li className="space-y-2">
        <span>Run:</span>
        {command && <UpdateCommand command={command} />}
      </li>
      <li>Start Codeberg again.</li>
    </ol>
  );
}
