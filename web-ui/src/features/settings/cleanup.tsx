import { CleanupConfirmation, CleanupSelection } from './cleanup-confirmation';

import { useProjectApi } from '@/features/projects/project-api';

import { useEffect, useState } from 'react';
import { previewCleanup, type CleanupCategory, type CleanupPreview } from './resources';
import { ErrorNotice } from '@/shared/ui/ui';
import { Reveal } from '@/shared/ui/reveal';
import type { CleanupPreviewErrorProps } from './settings';
import { useCleanupRemoval } from './use-cleanup-removal';

export function CleanupPanel() {
  const state = useCleanupPanel();

  return <CleanupPanelView {...state} />;
}

function useCleanupPanel() {
  const { fetch: api } = useProjectApi();
  const [days, setDays] = useState(30);
  const [selected, setSelected] = useState<CleanupCategory[]>([]);
  const [confirming, setConfirming] = useState(false);
  const [revision, setRevision] = useState(0);
  const { preview, previewError } = useCleanupPreview(days, api, revision);

  const removal = useCleanupRemoval({
    selected,
    days,
    api,
    onSettled: (succeeded) => {
      setConfirming(false);
      if (succeeded) setSelected([]);
      setRevision((value) => value + 1);
    },
  });

  const count =
    preview?.categories.filter((row) => selected.includes(row.category)).reduce((sum, row) => sum + row.count, 0) ?? 0;

  return {
    previewError,
    setRevision,
    preview,
    days,
    setDays,
    setConfirming,
    selected,
    setSelected,
    confirming,
    count,
    ...removal,
  };
}

type CleanupPanelViewProps = ReturnType<typeof useCleanupPanel>;

export function CleanupPanelView(state: CleanupPanelViewProps) {
  return (
    <section className="space-y-5" aria-label="Free up resources">
      <div>
        <h2 className="settings-panel-heading text-lg font-semibold">Free up resources</h2>
        <p className="mt-1 text-sm text-muted-foreground">
          Permanently delete old data to free space.
        </p>
      </div>
      <CleanupPreviewError state={state} />
      <CleanupSelection
        preview={state.preview}
        previewError={state.previewError}
        days={state.days}
        setDays={state.setDays}
        setConfirming={state.setConfirming}
        setResult={state.setResult}
        setError={state.setError}
        selected={state.selected}
        setSelected={state.setSelected}
        busy={state.busy}
      />
      <Reveal label="What is always kept">
        <p className="max-w-prose pb-1 text-xs leading-5 text-muted-foreground">
          Source records and job receipts stay, so deleted data is not regenerated on restart. New feedback or code
          changes can still create new training or knowledge data.
        </p>
      </Reveal>
      <CleanupConfirmation
        confirming={state.confirming}
        count={state.count}
        selected={state.selected}
        busy={state.busy}
        remove={state.remove}
        setConfirming={state.setConfirming}
      />
      {state.error && (
        <p role="alert" className="text-sm text-destructive">
          {state.error}
        </p>
      )}
      {state.result && (
        <p role="status" className="text-sm">
          {state.result}
        </p>
      )}
    </section>
  );
}

export type CleanupConfirmationProps = Pick<
  Parameters<typeof CleanupPanelView>[0],
  'confirming' | 'count' | 'selected' | 'busy' | 'remove' | 'setConfirming'
>;

export type CleanupSelectionProps = Pick<
  Parameters<typeof CleanupPanelView>[0],
  | 'preview'
  | 'previewError'
  | 'days'
  | 'setDays'
  | 'setConfirming'
  | 'setResult'
  | 'setError'
  | 'selected'
  | 'setSelected'
  | 'busy'
>;

function CleanupPreviewError({ state }: CleanupPreviewErrorProps) {
  return (
    state.previewError && (
      <ErrorNotice
        title="Could not calculate cleanup totals"
        detail={state.previewError}
        onRetry={() => state.setRevision((value) => value + 1)}
      />
    )
  );
}

/** Cleanup totals for the chosen age; `revision` forces a recount after a deletion or retry. */
function useCleanupPreview(days: number, api: typeof fetch, revision: number) {
  const [preview, setPreview] = useState<CleanupPreview>();
  const [previewError, setPreviewError] = useState('');

  useEffect(() => {
    let active = true;
    setPreview(undefined);
    setPreviewError('');

    void previewCleanup(days, api)
      .then((value) => {
        if (active) setPreview(value);
      })
      .catch((failure: unknown) => {
        if (active) setPreviewError(String(failure));
      });

    return () => {
      active = false;
    };
  }, [days, revision]);

  return { preview, previewError };
}
