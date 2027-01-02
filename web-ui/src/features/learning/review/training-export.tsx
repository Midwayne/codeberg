import { useId, useState } from 'react';

import { actionClass } from '@/shared/ui/button-styles';

import { useProjectApi } from '@/features/projects/project-api';
import { downloadDataset, EXPORT_OPTIONS, type ExportType } from './training-export-api';

function useDatasetDownload() {
  const { fetch: api } = useProjectApi();
  const [type, setType] = useState<ExportType>('query-positive-negative');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  async function download() {
    setBusy(true);
    setError('');

    try {
      await downloadDataset(type, api);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setBusy(false);
    }
  }

  return { type, setType, busy, error, download };
}

/** Approved examples leave Codeberg only as files you download; training runs elsewhere. */
export function TrainingExport() {
  const state = useDatasetDownload();
  const id = useId();

  return (
    <section className="space-y-3 border-b border-border pb-6" aria-labelledby={`${id}-heading`}>
      <div className="space-y-1">
        <h3 id={`${id}-heading`} className="text-sm font-semibold">
          Download training data
        </h3>
        <p className="max-w-prose text-xs leading-5 text-muted-foreground">
          Approved examples as JSONL for fine-tuning, preference tuning or evaluation outside Codeberg. A file can be
          empty until you review examples.
        </p>
      </div>
      <DatasetPicker id={id} state={state} />
      {state.error && (
        <p role="alert" className="text-sm leading-6 text-destructive">
          Could not download the dataset. {state.error}
        </p>
      )}
    </section>
  );
}

type DatasetPickerProps = { id: string; state: ReturnType<typeof useDatasetDownload> };

function DatasetPicker({ id, state }: DatasetPickerProps) {
  return (
    <div className="flex flex-wrap items-center gap-2">
      <label htmlFor={id} className="sr-only">
        Dataset
      </label>
      <select
        id={id}
        value={state.type}
        disabled={state.busy}
        onChange={(event) => state.setType(event.currentTarget.value as ExportType)}
        className="min-h-11 rounded-lg border border-border bg-background px-3 py-2 text-sm md:min-h-9 md:py-1.5"
      >
        {EXPORT_OPTIONS.map((option) => (
          <option key={option.type} value={option.type}>
            {option.label}
          </option>
        ))}
      </select>
      <button type="button" className={actionClass} disabled={state.busy} onClick={() => void state.download()}>
        {state.busy ? 'Downloading…' : 'Download JSONL'}
      </button>
    </div>
  );
}
