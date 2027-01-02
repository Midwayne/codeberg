import { parseDocBlocks, type DocBlock } from './blocks';
import { DocsChecklist } from './checklist';
import { DocsCards, DocsDetails } from './disclosure';
import { DocsMarkdown } from './markdown';
import { DocsTabs } from './tabs';
import { DocsFlow } from '@/docs/diagrams/flow';
import { DocsDiagram } from '@/docs/diagrams/registry';

/** Render a page's Markdown, turning `::: kind` containers into interactive blocks. */
export function DocsBody({ page, content }: { page: string; content: string }) {
  return (
    <div className="docs-prose mt-8">
      {parseDocBlocks(content).map((block, index) => <DocsBlock key={index} page={page} block={block} />)}
    </div>
  );
}

function DocsBlock({ page, block }: { page: string; block: DocBlock }) {
  switch (block.kind) {
    case 'markdown':
      return <DocsMarkdown>{block.text}</DocsMarkdown>;
    case 'details':
      return <DocsDetails title={block.title} text={block.text} />;
    case 'tabs':
      return <DocsTabs tabs={block.tabs} />;
    case 'checklist':
      return <DocsChecklist page={page} items={block.items} />;
    case 'cards':
      return <DocsCards cards={block.cards} />;
    case 'flow':
      return <DocsFlow title={block.title} steps={block.steps} loop={block.loop} />;
    case 'diagram':
      return <DocsDiagram name={block.name} caption={block.caption} />;
    default:
      return block satisfies never;
  }
}

/** Minutes to read what a page shows before any details are expanded. */
export function readingMinutes(markdown: string): number {
  const collapsed = parseDocBlocks(markdown).flatMap((block) => (block.kind === 'details' ? [block.text] : []));
  const words = wordCount(markdown) - collapsed.reduce((total, text) => total + wordCount(text), 0);

  return Math.max(1, Math.ceil(words / 230));
}

function wordCount(text: string): number {
  return text.split(/\s+/).filter(Boolean).length;
}
