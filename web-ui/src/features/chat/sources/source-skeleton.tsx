import '@/shared/ui/loading-skeleton.css';

/* Indent and length of each placeholder row, in characters: a small file's shape, not random noise. */
const ROWS: [indent: number, length: number][] = [
  [0, 30], [0, 22], [0, 0], [0, 38], [2, 44], [4, 28], [2, 2], [0, 0],
  [2, 36], [4, 40], [4, 24], [2, 2], [0, 0], [2, 32], [0, 2], [0, 0],
  [0, 42], [2, 34], [2, 46], [4, 30], [2, 2], [0, 2],
];

/**
 * Shown while a cited file loads. Rows match the real code view's height and
 * gutter so nothing shifts when the file arrives; the reveal wrapper holds it
 * back briefly so fast reads never flash a placeholder.
 */
export function SourceSkeleton({ name }: { name: string }) {
  return (
    <div className="ui-loading-reveal">
      <div role="status" className="min-h-0 flex-1 overflow-hidden py-2">
        <span className="sr-only">Opening {name}…</span>

        <div aria-hidden className="font-mono text-xs leading-5">
          {ROWS.map(([indent, length], index) => (
            <SkeletonRow key={index} indent={indent} length={length} />
          ))}
        </div>
      </div>
    </div>
  );
}

function SkeletonRow({ indent, length }: { indent: number; length: number }) {
  return (
    <div className="flex h-5 items-center border-l-2 border-transparent pr-4">
      <span className="box-content flex w-[2ch] shrink-0 justify-end pr-3 pl-2">
        <span className="ui-loading-line" style={{ width: '1.5ch', height: '0.4rem' }} />
      </span>

      {length > 0 && (
        <span
          className="ui-loading-line"
          style={{ width: `${length}ch`, maxWidth: '100%', height: '0.5rem', marginLeft: `${indent}ch` }}
        />
      )}
    </div>
  );
}
