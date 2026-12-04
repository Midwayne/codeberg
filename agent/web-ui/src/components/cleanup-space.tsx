import { formatBytes, type CleanupCategory } from '../lib/resources';
import { labels } from './settings-styles';

import './cleanup-space.css';

type CleanupRow = { category: CleanupCategory; count: number; bytes: number };

type CleanupSpaceProps = { rows: CleanupRow[] | undefined; selected: CleanupCategory[] };

/* How the matching data splits by category, with the selection lit up. */
export function CleanupSpace({ rows = [], selected }: CleanupSpaceProps) {
  const total = rows.reduce((sum, row) => sum + row.bytes, 0);
  const chosen = rows.filter((row) => selected.includes(row.category));
  const bytes = chosen.reduce((sum, row) => sum + row.bytes, 0);
  const count = chosen.reduce((sum, row) => sum + row.count, 0);

  return (
    <div className="cleanup-space">
      <p className="cleanup-space-value">
        {formatBytes(bytes)} <span>to free · {count} files</span>
      </p>

      <div className="cleanup-space-bar" role="img" aria-label={`${formatBytes(bytes)} of ${formatBytes(total)} selected`}>
        {rows.map((row) => (
          <span
            key={row.category}
            data-category={row.category}
            data-selected={selected.includes(row.category)}
            style={{ flexGrow: total ? row.bytes : 1 }}
            title={`${labels[row.category]} · ${formatBytes(row.bytes)}`}
          />
        ))}
      </div>

      <p className="cleanup-space-legend" aria-hidden="true">
        {rows.map((row) => (
          <span key={row.category} data-category={row.category}>
            <span className="cleanup-space-dot" />
            {labels[row.category]} {formatBytes(row.bytes)}
          </span>
        ))}
      </p>
    </div>
  );
}
