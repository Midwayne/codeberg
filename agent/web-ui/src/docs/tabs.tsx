import { useId, useRef, type KeyboardEvent } from 'react';
import type { DocTab } from './blocks';
import { DocsMarkdown } from './markdown';
import { useStored } from './stored';

/**
 * Alternatives such as providers or install methods. Groups with the same labels
 * share one choice, so picking Anthropic once selects it everywhere.
 */
export function DocsTabs({ tabs }: { tabs: DocTab[] }) {
  const id = useId();
  const list = useRef<HTMLDivElement>(null);
  const labels = tabs.map((tab) => tab.label);
  const [stored, choose] = useStored(`tab:${labels.join('|')}`, labels[0]!);
  const selected = Math.max(0, labels.indexOf(stored));

  function move(event: KeyboardEvent<HTMLDivElement>) {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[event.key];
    const edge = { Home: 0, End: tabs.length - 1 }[event.key];
    if (step === undefined && edge === undefined) return;

    event.preventDefault();

    const next = edge ?? (selected + step! + tabs.length) % tabs.length;
    choose(labels[next]!);
    list.current?.querySelectorAll<HTMLButtonElement>('[role="tab"]')[next]?.focus();
  }

  return (
    <div className="docs-tabs">
      <div ref={list} role="tablist" aria-label="Choose an option" onKeyDown={move} className="docs-tablist">
        {tabs.map((tab, index) => (
          <button key={tab.label} type="button" role="tab" id={`${id}-tab-${index}`}
            aria-selected={index === selected} aria-controls={`${id}-panel-${index}`}
            tabIndex={index === selected ? 0 : -1} onClick={() => choose(tab.label)}>
            {tab.label}
          </button>
        ))}
      </div>
      {tabs.map((tab, index) => (
        <div key={tab.label} role="tabpanel" id={`${id}-panel-${index}`} aria-labelledby={`${id}-tab-${index}`}
          hidden={index !== selected} className="docs-tabpanel">
          <DocsMarkdown>{tab.text}</DocsMarkdown>
        </div>
      ))}
    </div>
  );
}
