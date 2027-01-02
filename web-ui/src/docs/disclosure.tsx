import { ArrowRight, ChevronRight } from 'lucide-react';
import type { DocCard } from './blocks';
import { DocsMarkdown } from './markdown';

/** Reference detail stays one click away instead of lengthening every page. */
export function DocsDetails({ title, text }: { title: string; text: string }) {
  return (
    <details className="docs-details">
      <summary>
        <ChevronRight aria-hidden="true" className="docs-details-chevron size-4 shrink-0" />
        <span>{title}</span>
      </summary>
      <div className="docs-details-body">
        <DocsMarkdown>{text}</DocsMarkdown>
      </div>
    </details>
  );
}

export function DocsCards({ cards }: { cards: DocCard[] }) {
  return (
    <ul className="docs-cards">
      {cards.map((card) => (
        <li key={card.href}>
          <a href={card.href} className="docs-card">
            <span className="docs-card-title">{card.title}<ArrowRight aria-hidden="true" className="size-4" /></span>
            {card.text && <span className="docs-card-text">{card.text}</span>}
          </a>
        </li>
      ))}
    </ul>
  );
}
