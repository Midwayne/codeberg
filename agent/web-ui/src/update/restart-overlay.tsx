import { Loader2 } from 'lucide-react';

import { buttonClass } from '../components/button-styles';
import { Dialog } from '../components/dialog';
import type { RestartPhase } from './store';

type RestartOverlayProps = { phase: RestartPhase; version?: string; reload?: () => void };

/** Covers the page while the launcher restarts; the store reloads it when Codeberg is back. */
export function RestartOverlay({ phase, version, reload = () => location.reload() }: RestartOverlayProps) {
  if (phase !== 'waiting' && phase !== 'stalled') return null;

  const stalled = phase === 'stalled';

  return (
    <Dialog label="Restarting Codeberg" onClose={() => undefined} preventClose
      className="m-auto w-[min(26rem,calc(100vw-2rem))]">
      <div className="flex flex-col items-center gap-3 px-6 py-8 text-center" aria-live="polite">
        {!stalled && <Loader2 aria-hidden="true" className="size-6 animate-spin text-muted-foreground motion-reduce:animate-none" />}
        <h2 className="text-lg font-semibold">{stalled ? 'Codeberg hasn’t come back yet' : 'Restarting Codeberg…'}</h2>
        <p className="text-sm leading-6 text-muted-foreground">
          {stalled
            ? 'It may still be starting up. Check the terminal where you ran codeberg, then reload this page.'
            : `Switching to ${version ?? 'the new version'}. This page reloads by itself.`}
        </p>
        {stalled && (
          <button type="button" onClick={reload}
            className={`${buttonClass} mt-2 border-transparent bg-primary font-medium text-primary-foreground hover:bg-primary/90`}>
            Reload page
          </button>
        )}
      </div>
    </Dialog>
  );
}
