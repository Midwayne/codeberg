import { useId } from 'react';
import { Check, RotateCcw } from 'lucide-react';
import { DocsMarkdown } from './markdown';
import { useStored } from './stored';

/** A setup path readers tick off as they go; progress stays in this browser. */
export function DocsChecklist({ page, items }: { page: string; items: string[] }) {
  const id = useId();
  const [done, setDone] = useStored<number[]>(`checklist:${page}`, []);
  const finished = items.filter((_, index) => done.includes(index)).length;

  function toggle(index: number) {
    setDone(done.includes(index) ? done.filter((item) => item !== index) : [...done, index]);
  }

  return (
    <section aria-label="Setup progress" className="docs-checklist">
      <div className="docs-checklist-head">
        <span id={`${id}-progress`} className="text-sm font-medium">{finished === items.length ? 'All set' : `${finished} of ${items.length} done`}</span>
        {finished > 0 && (
          <button type="button" onClick={() => setDone([])} className="docs-checklist-reset">
            <RotateCcw aria-hidden="true" className="size-3.5" />Reset
          </button>
        )}
      </div>
      <div className="docs-checklist-bar" role="progressbar" aria-labelledby={`${id}-progress`}
        aria-valuemin={0} aria-valuemax={items.length} aria-valuenow={finished}>
        <span style={{ width: `${(finished / items.length) * 100}%` }} />
      </div>
      <ol>
        {items.map((item, index) => (
          <li key={item} data-done={done.includes(index) || undefined}>
            <button type="button" role="checkbox" aria-checked={done.includes(index)}
              aria-labelledby={`${id}-item-${index}`} onClick={() => toggle(index)} className="docs-check">
              <Check aria-hidden="true" className="size-3.5" />
            </button>
            <div id={`${id}-item-${index}`} className="min-w-0"><DocsMarkdown>{item}</DocsMarkdown></div>
          </li>
        ))}
      </ol>
    </section>
  );
}
