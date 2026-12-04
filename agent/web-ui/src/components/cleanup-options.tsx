import { labels, descriptions, buttonClass } from './settings-styles';

import { formatBytes, type CleanupCategory, type CleanupPreview } from '../lib/resources';
import { Select } from './ui';
import { CleanupSpace, fileCount, selectedTotals } from './cleanup-space';

type CleanupOptionsProps = {
  preview?: CleanupPreview;
  selected: CleanupCategory[];
  onSelect: (value: CleanupCategory[]) => void;
  unavailable?: boolean;
  days: number;
  onDays: (value: number) => void;
  busy: boolean;
  onDelete: () => void;
};

export function CleanupOptions({
  preview,
  unavailable,
  selected,
  onSelect,
  days,
  onDays,
  busy,
  onDelete,
}: CleanupOptionsProps) {
  const rows = preview?.categories;
  const { count } = selectedTotals(rows ?? [], selected);

  return (
    <div className="space-y-4">
      <CleanupAge days={days} busy={busy} onDays={onDays} />
      <CleanupCategories
        busy={busy}
        preview={preview}
        rows={rows}
        selected={selected}
        onSelect={onSelect}
        unavailable={unavailable}
      />
      <div className="flex flex-wrap items-end justify-between gap-3">
        <div className="min-w-0 flex-1">
          <CleanupSpace rows={rows} selected={selected} unavailable={unavailable} />
        </div>
        <button
          type="button"
          disabled={busy || !preview || !count}
          onClick={onDelete}
          className={`${buttonClass} text-destructive`}
        >
          Delete selected data…
        </button>
      </div>
    </div>
  );
}

type CleanupCategoriesProps = Pick<
  Parameters<typeof CleanupOptions>[0],
  'busy' | 'preview' | 'selected' | 'onSelect' | 'unavailable'
> & { rows: { category: CleanupCategory; count: number; bytes: number }[] | undefined };

function CleanupCategories({ busy, preview, rows, selected, onSelect, unavailable }: CleanupCategoriesProps) {
  return (
    <fieldset disabled={busy || !preview} className="space-y-3">
      <legend className="sr-only">Data to delete</legend>
      {(['chats', 'training', 'knowledge'] as const).map((category) => {
        const row = rows?.find((item) => item.category === category);
        return (
          <label key={category} className="flex cursor-pointer items-start gap-3 rounded-xl border border-border p-4">
            <input
              type="checkbox"
              checked={selected.includes(category)}
              onChange={(event) =>
                onSelect(
                  event.currentTarget.checked ? [...selected, category] : selected.filter((item) => item !== category),
                )
              }
              className="mt-1 size-5 shrink-0 accent-primary"
            />
            <span className="min-w-0 flex-1">
              <span data-category={category} className="flex items-center gap-2 text-sm font-medium">
                <span className="cleanup-space-dot" aria-hidden="true" />
                {labels[category]}
              </span>
              <span className="mt-1 block max-w-prose text-xs leading-5 text-muted-foreground">{descriptions[category]}</span>
            </span>
            <span className="shrink-0 text-right text-xs tabular-nums text-muted-foreground">
              {row ? (
                <>
                  {fileCount(row.count)}
                  <br />
                  {formatBytes(row.bytes)}
                </>
              ) : unavailable ? (
                'Unavailable'
              ) : (
                'Calculating…'
              )}
            </span>
          </label>
        );
      })}
    </fieldset>
  );
}

type CleanupAgeProps = Pick<Parameters<typeof CleanupOptions>[0], 'days' | 'busy' | 'onDays'>;

function CleanupAge({ days, busy, onDays }: CleanupAgeProps) {
  return (
    <label className="block text-sm font-medium">
      Older than{' '}
      <Select
        value={days}
        disabled={busy}
        onChange={(event) => onDays(Number(event.currentTarget.value))}
        wrapperClassName="ml-2"
      >
        {[7, 30, 90, 365].map((value) => (
          <option key={value} value={value}>
            {value} days
          </option>
        ))}
        <option value={0}>All ages</option>
      </Select>
    </label>
  );
}
