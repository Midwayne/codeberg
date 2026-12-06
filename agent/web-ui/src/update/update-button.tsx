import { CircleArrowUp } from 'lucide-react';
import { useRef, useState } from 'react';

import { MotionPresence } from '../components/motion-presence';
import { RestartOverlay } from './restart-overlay';
import { UpdateDialog } from './update-dialog';
import { useUpdate, type UseUpdate } from './use-update';

export function UpdateButton() {
  return <UpdateButtonView {...useUpdate()} />;
}

/**
 * The header's update indicator. It appears only when there is something to
 * do: a downloaded release to restart into, or a manual update to run.
 */
export function UpdateButtonView({ snapshot, restart }: UseUpdate) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const { status } = snapshot;
  const ready = status?.state === 'ready';
  const visible = ready || status?.state === 'available';

  const close = () => {
    setOpen(false);
    button.current?.focus();
  };

  return (
    <>
      {visible && (
        <button type="button" ref={button} onClick={() => setOpen(true)}
          aria-label={ready ? `Restart to update to ${status.latest}` : `Update available: ${status.latest}`}
          title={ready ? 'An update is downloaded — restart to use it' : 'A new version of Codeberg is available'}
          className={ready
            ? 'ml-1 inline-flex h-11 shrink-0 items-center gap-1.5 rounded-full bg-primary px-3 text-xs font-medium text-primary-foreground transition-colors hover:bg-primary/90 sm:h-9 md:h-8'
            : 'ml-1 inline-flex h-11 shrink-0 items-center gap-1.5 rounded-full border border-border px-3 text-xs text-muted-foreground transition-colors hover:bg-accent hover:text-foreground sm:h-9 md:h-8'}>
          <CircleArrowUp aria-hidden="true" className="size-4" />
          <span className="hidden sm:inline">{ready ? 'Restart to update' : 'Update available'}</span>
        </button>
      )}
      <MotionPresence visible={visible && open && snapshot.restart !== 'waiting' && snapshot.restart !== 'stalled'}>
        {status && <UpdateDialog status={status} error={snapshot.error} busy={snapshot.restart === 'requesting'}
          onClose={close} onRestart={() => void restart()} />}
      </MotionPresence>
      <RestartOverlay phase={snapshot.restart} version={status?.latest} />
    </>
  );
}
